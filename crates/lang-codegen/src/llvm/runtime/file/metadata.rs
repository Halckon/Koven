//! SPEC-1595：文件元数据与目录创建的宿主 helper（Guide 13 文件元数据与目录创建）。
//!
//! - `i64 koven.file.metadata(ptr path, i64 path_length, i32 follow)`：`fstatat(AT_FDCWD, …)`，
//!   `follow` 为 0 时带 `AT_SYMLINK_NOFOLLOW`（`linkMetadata`），EINTR 重试；成功返回打包句柄。
//! - `i64 koven.file.handle_metadata(i64 fd)`：对已打开描述符 `fstat`，EINTR 重试；不移动位置，
//!   不按路径重新查找。
//!
//! 两者的句柄与 `load` 同布局 `{ i64 size, ptr data }`，数据为 [`METADATA_BYTES`] 字节：
//!
//! ```text
//! byte 0 kind（0 File、1 Directory、2 Symlink、3 Other）
//! byte 1 flags（bit0 size、bit1 modifiedTimeNanos 有值）
//! bytes 8..16 size、16..24 modifiedTimeNanos、24..32 st_dev、32..40 st_ino（i64 LE；无值时为 0）
//! ```
//!
//! 修改时间在 128 位整数上计算 `秒 × 10⁹ + 纳秒`，最后检查是否落在 Long 范围内；纳秒越界或结果
//! 超出范围时无值，不回绕。`st_dev`／`st_ino` 只供 `File.isSameFile` 比较，不公开。
//!
//! - `i32 koven.directory.create(ptr path, i64 path_length, i32 all)`：`mkdir(…, 0777)` 受 umask
//!   约束，EINTR 重试。`all` 为 0 时只建最后一级，EEXIST 返回 [`ALREADY_EXISTS`]。`all` 非零时逐级
//!   创建：空路径直接交给宿主；去掉末尾分隔，只剩分隔的绝对路径视为 `/`；每级 EEXIST 后以跟随链接的
//!   `fstatat` 复核，是目录则继续，否则返回 [`NOT_A_DIRECTORY`]，复核失败按原因表分类，不重试 mkdir。
//!   失败不回滚已建成的上级目录。成功返回 0。

use super::directory::{MODE_BITS, STAT_SIZE};
use super::*;

/// 单级创建遇到已存在的对象；Koven 侧归为 Other（"already exists"）。
const ALREADY_EXISTS: i32 = -12;
/// 逐级创建遇到已存在但不是目录的对象；Koven 侧归为 Other（"already exists and is not a directory"）。
const NOT_A_DIRECTORY: i32 = -13;
/// 元数据句柄的数据字节数。
const METADATA_BYTES: u64 = 40;
const SLASH: u64 = b'/' as u64;
const NANOS_PER_SECOND: u64 = 1_000_000_000;
const ST_MTIME_OFFSET: u64 = std::mem::offset_of!(libc::stat, st_mtime) as u64;
const ST_MTIME_NSEC_OFFSET: u64 = std::mem::offset_of!(libc::stat, st_mtime_nsec) as u64;
const ST_DEV_OFFSET: u64 = std::mem::offset_of!(libc::stat, st_dev) as u64;
const ST_INO_OFFSET: u64 = std::mem::offset_of!(libc::stat, st_ino) as u64;
const DEV_BITS: u32 = (std::mem::size_of::<libc::dev_t>() * 8) as u32;
const _: () = assert!(std::mem::size_of::<libc::time_t>() == 8);
const _: () = assert!(std::mem::size_of::<libc::c_long>() == 8);
const _: () = assert!(std::mem::size_of::<libc::ino_t>() == 8);

impl<'ctx> Natives<'ctx> {
    pub(super) fn declare_fstatat(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, pointer) = (self.int, self.pointer);
        declare(
            llvm,
            "fstatat",
            int.fn_type(
                &[int.into(), pointer.into(), pointer.into(), int.into()],
                false,
            ),
        )
    }

    /// 读取 `stat_buffer` 内 `offset` 处的整数字段并扩展为 i64（`signed` 决定符号扩展）。
    fn stat_field(
        &self,
        b: &Builder<'ctx>,
        stat_buffer: PointerValue<'ctx>,
        offset: u64,
        bits: u32,
        signed: bool,
        name: &str,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let ty = match bits {
            16 => self.context.i16_type(),
            32 => self.context.i32_type(),
            _ => self.context.i64_type(),
        };
        // SAFETY: stat_buffer holds a full libc::stat; the field lies at its libc-defined offset.
        let address = unsafe {
            b.build_in_bounds_gep(
                self.context.i8_type(),
                stat_buffer,
                &[self.size.const_int(offset, false)],
                name,
            )?
        };
        let value = b.build_load(ty, address, name)?.into_int_value();
        if bits == 64 {
            return Ok(value);
        }
        Ok(if signed {
            b.build_int_s_extend(value, self.long, name)?
        } else {
            b.build_int_z_extend(value, self.long, name)?
        })
    }

    /// 把 `stat_buffer` 打包为元数据句柄并返回（分配失败返回 [`ALLOCATION_FAILED`]）。
    fn return_metadata(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        stat_buffer: PointerValue<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let (long, size) = (self.long, self.size);
        let i8 = self.context.i8_type();
        let wide = self.context.i128_type();
        let block = |name| self.context.append_basic_block(function, name);
        let format = self.stat_format(b, stat_buffer)?;
        let mode = format.get_type();
        let is = |bits: libc::mode_t, name: &str| {
            b.build_int_compare(
                IntPredicate::EQ,
                format,
                mode.const_int(bits as u64, false),
                name,
            )
        };
        let regular = is(libc::S_IFREG, "regular")?;
        let pick = |condition: IntValue<'ctx>, code: u64, rest: IntValue<'ctx>, name: &str| {
            b.build_select(condition, i8.const_int(code, false), rest, name)
                .map(|value| value.into_int_value())
        };
        let kind = i8.const_int(3, false);
        let kind = pick(is(libc::S_IFLNK, "symlink")?, 2, kind, "kind_symlink")?;
        let kind = pick(is(libc::S_IFDIR, "dir")?, 1, kind, "kind_dir")?;
        let kind = pick(regular, 0, kind, "kind")?;
        let file_size = self.stat_file_size(b, stat_buffer)?;
        // 同 Directory.list：负的 st_size 不可信，视为没有大小。
        let has_size = b.build_and(
            regular,
            b.build_int_compare(IntPredicate::SGE, file_size, long.const_zero(), "size_ok")?,
            "has_size",
        )?;
        let seconds = self.stat_field(b, stat_buffer, ST_MTIME_OFFSET, 64, true, "mtime_sec")?;
        let nanos =
            self.stat_field(b, stat_buffer, ST_MTIME_NSEC_OFFSET, 64, true, "mtime_nsec")?;
        let nanos_valid = b.build_and(
            b.build_int_compare(IntPredicate::SGE, nanos, long.const_zero(), "nsec_low")?,
            b.build_int_compare(
                IntPredicate::SLT,
                nanos,
                long.const_int(NANOS_PER_SECOND, false),
                "nsec_high",
            )?,
            "nsec_valid",
        )?;
        // 128 位内不会溢出；中间乘积超出 64 位不代表结果超出 Long，最后才检查范围。
        let total = b.build_int_add(
            b.build_int_mul(
                b.build_int_s_extend(seconds, wide, "sec_wide")?,
                wide.const_int(NANOS_PER_SECOND, false),
                "sec_nanos",
            )?,
            b.build_int_s_extend(nanos, wide, "nsec_wide")?,
            "total_nanos",
        )?;
        let fits = b.build_and(
            b.build_int_compare(
                IntPredicate::SGE,
                total,
                b.build_int_s_extend(long.const_int(i64::MIN as u64, true), wide, "min")?,
                "above_min",
            )?,
            b.build_int_compare(
                IntPredicate::SLE,
                total,
                b.build_int_s_extend(long.const_int(i64::MAX as u64, true), wide, "max")?,
                "below_max",
            )?,
            "fits",
        )?;
        let has_time = b.build_and(nanos_valid, fits, "has_time")?;
        let modified = b.build_int_truncate(total, long, "modified")?;
        let device = self.stat_field(b, stat_buffer, ST_DEV_OFFSET, DEV_BITS, false, "dev")?;
        let inode = self.stat_field(b, stat_buffer, ST_INO_OFFSET, 64, false, "ino")?;
        let flag = |condition: IntValue<'ctx>, bit: u64, name: &str| {
            b.build_select(condition, i8.const_int(bit, false), i8.const_zero(), name)
                .map(|value| value.into_int_value())
        };
        let flags = b.build_or(
            flag(has_size, 1, "size_flag")?,
            flag(has_time, 2, "time_flag")?,
            "flags",
        )?;
        let keep = |condition: IntValue<'ctx>, value: IntValue<'ctx>, name: &str| {
            b.build_select(condition, value, long.const_zero(), name)
                .map(|value| value.into_int_value())
        };
        let fields = [
            keep(has_size, file_size, "size_field")?,
            keep(has_time, modified, "time_field")?,
            device,
            inode,
        ];
        let no_buffer = block("metadata_no_buffer");
        let fill = block("metadata_fill");
        let data = self
            .call(
                b,
                self.malloc,
                &[size.const_int(METADATA_BYTES, false).into()],
                "metadata",
            )?
            .into_pointer_value();
        b.build_conditional_branch(b.build_is_null(data, "metadata_failed")?, no_buffer, fill)?;
        b.position_at_end(no_buffer);
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;
        b.position_at_end(fill);
        b.build_store(data, kind)?;
        // SAFETY: data holds METADATA_BYTES bytes; offset 1 and the 8-byte fields at 8..40 are in bounds.
        let flag_slot =
            unsafe { b.build_in_bounds_gep(i8, data, &[size.const_int(1, false)], "flag_slot")? };
        b.build_store(flag_slot, flags)?;
        for (index, field) in fields.into_iter().enumerate() {
            let offset = 8 * (index as u64 + 1);
            // SAFETY: see above; each field occupies 8 bytes inside the METADATA_BYTES allocation.
            let slot = unsafe {
                b.build_in_bounds_gep(i8, data, &[size.const_int(offset, false)], "field_slot")?
            };
            b.build_store(slot, field)?;
        }
        self.return_buffer_handle(b, function, data, size.const_int(METADATA_BYTES, false))
    }

    /// 调用 `stat`（返回 int、失败设 errno），EINTR 重试；失败时先运行 `cleanup` 再返回分类码，
    /// 成功时把构建器留在 `done` 块。
    fn stat_retrying(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        call: &dyn Fn(&Builder<'ctx>) -> Result<IntValue<'ctx>, LlvmAdapterError>,
        cleanup: &dyn Fn(&Builder<'ctx>) -> Result<(), LlvmAdapterError>,
    ) -> Result<(), LlvmAdapterError> {
        let block = |name| self.context.append_basic_block(function, name);
        let attempt = block("stat_attempt");
        let errno_block = block("stat_errno");
        let failed = block("stat_failed");
        let done = block("stat_done");
        b.build_unconditional_branch(attempt)?;
        b.position_at_end(attempt);
        let status = call(b)?;
        let error =
            b.build_int_compare(IntPredicate::NE, status, self.constant(0), "stat_error")?;
        b.build_conditional_branch(error, errno_block, done)?;
        b.position_at_end(errno_block);
        let errno = self.errno_value(b)?;
        let interrupted = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::EINTR),
            "stat_eintr",
        )?;
        b.build_conditional_branch(interrupted, attempt, failed)?;
        b.position_at_end(failed);
        let status = self.classify(b, errno)?;
        cleanup(b)?;
        self.return_status(b, status)?;
        b.position_at_end(done);
        Ok(())
    }

    pub(super) fn define_metadata(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let fstatat = self.declare_fstatat(llvm)?;
        let function = self.function(
            llvm,
            "koven.file.metadata",
            long.fn_type(&[pointer.into(), size.into(), int.into()], false),
        );
        let path = function
            .get_nth_param(0)
            .expect("path")
            .into_pointer_value();
        let path_length = function.get_nth_param(1).expect("length").into_int_value();
        let follow = function.get_nth_param(2).expect("follow").into_int_value();
        let b = &self.context.create_builder();
        let entry = self.context.append_basic_block(function, "entry");
        let out_of_memory = self.context.append_basic_block(function, "out_of_memory");
        b.position_at_end(entry);
        let stat_buffer =
            b.build_alloca(long.array_type(STAT_SIZE.div_ceil(8) as u32), "stat_buffer")?;
        let c_path = self.c_path(b, function, path, path_length, out_of_memory)?;
        let follows = b.build_int_compare(IntPredicate::NE, follow, self.constant(0), "follows")?;
        let flags = b
            .build_select(
                follows,
                self.constant(0),
                self.constant(libc::AT_SYMLINK_NOFOLLOW),
                "stat_flags",
            )?
            .into_int_value();
        let call = |b: &Builder<'ctx>| -> Result<IntValue<'ctx>, LlvmAdapterError> {
            Ok(self
                .call(
                    b,
                    fstatat,
                    &[
                        self.constant(libc::AT_FDCWD).into(),
                        c_path.into(),
                        stat_buffer.into(),
                        flags.into(),
                    ],
                    "stat_status",
                )?
                .into_int_value())
        };
        let free_path = |b: &Builder<'ctx>| -> Result<(), LlvmAdapterError> {
            self.call_void(b, self.free, &[c_path.into()])
        };
        self.stat_retrying(b, function, &call, &free_path)?;
        free_path(b)?;
        self.return_metadata(b, function, stat_buffer)?;
        b.position_at_end(out_of_memory);
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;
        Ok(function)
    }

    pub(super) fn define_handle_metadata(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let long = self.long;
        let fstat = self.declare_fstat(llvm)?;
        let function = self.function(
            llvm,
            "koven.file.handle_metadata",
            long.fn_type(&[long.into()], false),
        );
        let fd = function.get_nth_param(0).expect("fd").into_int_value();
        let b = &self.context.create_builder();
        let entry = self.context.append_basic_block(function, "entry");
        b.position_at_end(entry);
        let stat_buffer =
            b.build_alloca(long.array_type(STAT_SIZE.div_ceil(8) as u32), "stat_buffer")?;
        let descriptor = b.build_int_truncate(fd, self.int, "descriptor")?;
        let call = |b: &Builder<'ctx>| -> Result<IntValue<'ctx>, LlvmAdapterError> {
            Ok(self
                .call(
                    b,
                    fstat,
                    &[descriptor.into(), stat_buffer.into()],
                    "stat_status",
                )?
                .into_int_value())
        };
        self.stat_retrying(b, function, &call, &|_| Ok(()))?;
        self.return_metadata(b, function, stat_buffer)?;
        Ok(function)
    }

    pub(super) fn define_directory_create(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let i8 = self.context.i8_type();
        // mode_t 在 Darwin 为 16 位、在 Linux 为 32 位；mkdir 不是变参函数，按实际宽度声明。
        let mode_type = if MODE_BITS == 16 {
            self.context.i16_type()
        } else {
            int
        };
        let mkdir = declare(
            llvm,
            "mkdir",
            int.fn_type(&[pointer.into(), mode_type.into()], false),
        )?;
        let fstatat = self.declare_fstatat(llvm)?;
        let function = self.function(
            llvm,
            "koven.directory.create",
            int.fn_type(&[pointer.into(), size.into(), int.into()], false),
        );
        let path = function
            .get_nth_param(0)
            .expect("path")
            .into_pointer_value();
        let length = function.get_nth_param(1).expect("length").into_int_value();
        let all = function.get_nth_param(2).expect("all").into_int_value();
        let b = &self.context.create_builder();
        let block = |name: &str| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let out_of_memory = block("out_of_memory");
        b.position_at_end(entry);
        let stat_buffer =
            b.build_alloca(long.array_type(STAT_SIZE.div_ceil(8) as u32), "stat_buffer")?;
        let end_slot = b.build_alloca(size, "end")?;
        let start_slot = b.build_alloca(size, "start")?;
        let cut_slot = b.build_alloca(size, "cut")?;
        let c_path = self.c_path(b, function, path, length, out_of_memory)?;
        let byte_at = |b: &Builder<'ctx>, index: IntValue<'ctx>, name: &str| {
            // SAFETY: callers keep index within the length + 1 bytes of c_path.
            let address = unsafe { b.build_in_bounds_gep(i8, c_path, &[index], name)? };
            Ok::<_, LlvmAdapterError>((address, b.build_load(i8, address, name)?.into_int_value()))
        };
        let is_slash = |b: &Builder<'ctx>, byte: IntValue<'ctx>, name: &str| {
            b.build_int_compare(IntPredicate::EQ, byte, i8.const_int(SLASH, false), name)
        };
        let finish = |b: &Builder<'ctx>, status: IntValue<'ctx>| {
            self.call_void(b, self.free, &[c_path.into()])?;
            b.build_return(Some(&status))?;
            Ok::<_, LlvmAdapterError>(())
        };
        // mkdir 当前 c_path（EINTR 重试）；成功转到 `created`，EEXIST 转到 `exists`，其他错误分类返回。
        let make = |b: &Builder<'ctx>, created, exists, name: &str| {
            let attempt = block(format!("{name}_mkdir").as_str());
            let errno_block = block(format!("{name}_errno").as_str());
            let not_exist = block(format!("{name}_not_exist").as_str());
            let failed = block(format!("{name}_failed").as_str());
            b.build_unconditional_branch(attempt)?;
            b.position_at_end(attempt);
            let status = self
                .call(
                    b,
                    mkdir,
                    &[c_path.into(), mode_type.const_int(0o777, false).into()],
                    "mkdir_status",
                )?
                .into_int_value();
            let error =
                b.build_int_compare(IntPredicate::NE, status, self.constant(0), "mkdir_error")?;
            b.build_conditional_branch(error, errno_block, created)?;
            b.position_at_end(errno_block);
            let errno = self.errno_value(b)?;
            // Darwin 的 mkdir("/") 报 EISDIR；与 EEXIST 同样表示对象已存在。
            let eexist = b.build_or(
                b.build_int_compare(
                    IntPredicate::EQ,
                    errno,
                    self.constant(libc::EEXIST),
                    "eexist",
                )?,
                b.build_int_compare(
                    IntPredicate::EQ,
                    errno,
                    self.constant(libc::EISDIR),
                    "eisdir",
                )?,
                "already",
            )?;
            b.build_conditional_branch(eexist, exists, not_exist)?;
            b.position_at_end(not_exist);
            let interrupted = b.build_int_compare(
                IntPredicate::EQ,
                errno,
                self.constant(libc::EINTR),
                "mkdir_eintr",
            )?;
            b.build_conditional_branch(interrupted, attempt, failed)?;
            b.position_at_end(failed);
            let status = self.classify(b, errno)?;
            finish(b, status)
        };

        let single = block("single");
        let multiple = block("multiple");
        let wants_all =
            b.build_int_compare(IntPredicate::NE, all, self.constant(0), "wants_all")?;
        let empty = b.build_int_compare(IntPredicate::EQ, length, size.const_zero(), "empty")?;
        // 空路径不切分：直接交给宿主（ENOENT → NotFound），逐级遍历不会因零级而成功。
        let all_nonempty =
            b.build_and(wants_all, b.build_not(empty, "nonempty")?, "all_nonempty")?;
        b.build_conditional_branch(all_nonempty, multiple, single)?;

        b.position_at_end(single);
        let single_created = block("single_created");
        let single_exists = block("single_exists");
        make(b, single_created, single_exists, "single")?;
        b.position_at_end(single_created);
        finish(b, self.constant(0))?;
        b.position_at_end(single_exists);
        // 单级：已存在即失败；逐级的空路径不会得到 EEXIST（宿主报 ENOENT）。
        finish(b, self.constant(ALREADY_EXISTS))?;

        // 逐级：先去掉末尾分隔（至少保留一个字节，只剩分隔的绝对路径即 `/`）。
        b.position_at_end(multiple);
        b.build_store(end_slot, length)?;
        let trim = block("trim");
        let trim_check = block("trim_check");
        let trimmed = block("trimmed");
        b.build_unconditional_branch(trim)?;
        b.position_at_end(trim);
        let end = b.build_load(size, end_slot, "end")?.into_int_value();
        let more = b.build_int_compare(IntPredicate::UGT, end, size.const_int(1, false), "more")?;
        b.build_conditional_branch(more, trim_check, trimmed)?;
        b.position_at_end(trim_check);
        let last = b.build_int_sub(end, size.const_int(1, false), "last")?;
        let (_, last_byte) = byte_at(b, last, "last_byte")?;
        let trailing = is_slash(b, last_byte, "trailing")?;
        let shrink = block("shrink");
        b.build_conditional_branch(trailing, shrink, trimmed)?;
        b.position_at_end(shrink);
        b.build_store(end_slot, last)?;
        b.build_unconditional_branch(trim)?;
        b.position_at_end(trimmed);
        let end = b.build_load(size, end_slot, "end")?.into_int_value();
        let (end_address, _) = byte_at(b, end, "end_byte")?;
        b.build_store(end_address, i8.const_zero())?;
        // 跳过开头的分隔：首段从第一个非分隔字节开始（绝对路径的前缀含开头的 `/`）。
        b.build_store(start_slot, size.const_zero())?;
        let lead = block("lead");
        let lead_check = block("lead_check");
        let lead_next = block("lead_next");
        let component = block("component");
        b.build_unconditional_branch(lead)?;
        b.position_at_end(lead);
        let start = b.build_load(size, start_slot, "start")?.into_int_value();
        let inside = b.build_int_compare(IntPredicate::ULT, start, end, "inside")?;
        b.build_conditional_branch(inside, lead_check, component)?;
        b.position_at_end(lead_check);
        let (_, byte) = byte_at(b, start, "lead_byte")?;
        b.build_conditional_branch(is_slash(b, byte, "lead_slash")?, lead_next, component)?;
        b.position_at_end(lead_next);
        b.build_store(
            start_slot,
            b.build_int_add(start, size.const_int(1, false), "next")?,
        )?;
        b.build_unconditional_branch(lead)?;

        // 找到本级的结束位置 cut（下一个分隔或 end），把 c_path[cut] 暂置 0 后 mkdir 前缀。
        b.position_at_end(component);
        let start = b.build_load(size, start_slot, "start")?.into_int_value();
        b.build_store(cut_slot, start)?;
        let scan = block("scan");
        let scan_check = block("scan_check");
        let scan_next = block("scan_next");
        let prefix = block("prefix");
        b.build_unconditional_branch(scan)?;
        b.position_at_end(scan);
        let cut = b.build_load(size, cut_slot, "cut")?.into_int_value();
        let before_end = b.build_int_compare(IntPredicate::ULT, cut, end, "before_end")?;
        b.build_conditional_branch(before_end, scan_check, prefix)?;
        b.position_at_end(scan_check);
        let (_, byte) = byte_at(b, cut, "scan_byte")?;
        b.build_conditional_branch(is_slash(b, byte, "scan_slash")?, prefix, scan_next)?;
        b.position_at_end(scan_next);
        b.build_store(
            cut_slot,
            b.build_int_add(cut, size.const_int(1, false), "next")?,
        )?;
        b.build_unconditional_branch(scan)?;

        b.position_at_end(prefix);
        let cut = b.build_load(size, cut_slot, "cut")?.into_int_value();
        let (cut_address, saved) = byte_at(b, cut, "cut_byte")?;
        b.build_store(cut_address, i8.const_zero())?;
        let level_created = block("level_created");
        let level_exists = block("level_exists");
        make(b, level_created, level_exists, "level")?;
        // EEXIST：跟随链接复核类型；复核失败按原因表分类，不重试 mkdir。
        b.position_at_end(level_exists);
        let call = |b: &Builder<'ctx>| -> Result<IntValue<'ctx>, LlvmAdapterError> {
            Ok(self
                .call(
                    b,
                    fstatat,
                    &[
                        self.constant(libc::AT_FDCWD).into(),
                        c_path.into(),
                        stat_buffer.into(),
                        self.constant(0).into(),
                    ],
                    "recheck_status",
                )?
                .into_int_value())
        };
        let free_path = |b: &Builder<'ctx>| -> Result<(), LlvmAdapterError> {
            self.call_void(b, self.free, &[c_path.into()])
        };
        // stat_retrying 的失败路径返回 i64；本函数返回 i32，因此在这里内联同样的重试。
        let attempt = block("recheck_attempt");
        let errno_block = block("recheck_errno");
        let recheck_failed = block("recheck_failed");
        let examined = block("recheck_examined");
        b.build_unconditional_branch(attempt)?;
        b.position_at_end(attempt);
        let status = call(b)?;
        let error =
            b.build_int_compare(IntPredicate::NE, status, self.constant(0), "recheck_error")?;
        b.build_conditional_branch(error, errno_block, examined)?;
        b.position_at_end(errno_block);
        let errno = self.errno_value(b)?;
        let interrupted = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::EINTR),
            "recheck_eintr",
        )?;
        b.build_conditional_branch(interrupted, attempt, recheck_failed)?;
        b.position_at_end(recheck_failed);
        let status = self.classify(b, errno)?;
        finish(b, status)?;
        b.position_at_end(examined);
        let format = self.stat_format(b, stat_buffer)?;
        let is_directory = b.build_int_compare(
            IntPredicate::EQ,
            format,
            format.get_type().const_int(libc::S_IFDIR as u64, false),
            "is_directory",
        )?;
        let not_directory = block("not_directory");
        b.build_conditional_branch(is_directory, level_created, not_directory)?;
        b.position_at_end(not_directory);
        free_path(b)?;
        b.build_return(Some(&self.constant(NOT_A_DIRECTORY)))?;

        // 本级已是目录：恢复被截断的字节；到 end 即成功，否则跳过分隔继续下一级。
        b.position_at_end(level_created);
        let cut = b.build_load(size, cut_slot, "cut")?.into_int_value();
        let (cut_address, _) = byte_at(b, cut, "restore")?;
        b.build_store(cut_address, saved)?;
        let at_end = b.build_int_compare(IntPredicate::UGE, cut, end, "at_end")?;
        let done = block("done");
        let advance = block("advance");
        b.build_conditional_branch(at_end, done, advance)?;
        b.position_at_end(advance);
        b.build_store(start_slot, cut)?;
        b.build_unconditional_branch(lead)?;
        b.position_at_end(done);
        finish(b, self.constant(0))?;

        b.position_at_end(out_of_memory);
        b.build_return(Some(&self.constant(ALLOCATION_FAILED)))?;
        Ok(function)
    }
}

#[cfg(test)]
#[path = "metadata_tests.rs"]
mod tests;
