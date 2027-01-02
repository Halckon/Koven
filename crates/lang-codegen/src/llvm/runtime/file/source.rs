//! SPEC-1594：`koven.io.FileSource`、`stdin.readBytes` 与标准流信息的宿主 helper（Guide 13 文件读取流）。
//!
//! - `i64 koven.file.source_open(ptr path, i64 path_length)`：`O_RDONLY｜O_CLOEXEC` 阻塞打开（FIFO
//!   等到写者），EINTR 重试；打开后 `fstat` 同一描述符，目录在返回前关闭并报 [`IS_DIRECTORY`]。
//!   成功返回非负描述符；失败返回负分类码且不留下描述符。
//! - `i64 koven.file.read_chunk(i64 fd, i32 limit)`：调用方保证 `limit > 0`。至多 `limit` 字节
//!   （单次不超过 [`CHUNK_LIMIT`]）的一次宿主 `read`，EINTR 重试；读到字节时返回与 `load` 同布局的
//!   句柄 `{ i64 size, ptr data }`，EOF 返回 [`END_OF_INPUT`]，失败返回负分类码。不关闭描述符、
//!   不预读、不循环读满：短读按原样交付。
//! - `i64 koven.stream.info(i32 fd)`：对继承的标准流 `fstat` 一次，打包为同布局句柄：
//!
//! ```text
//! byte 0 kind（0 File、1 Directory、2 Pipe、3 Terminal、4 CharacterDevice、5 Socket、6 Other）
//! byte 1 flags（bit0 size、bit1 position、bit2 blockSize 有值）
//! bytes 8..16 size、16..24 position、24..32 blockSize（i64 LE；无值时为 0）
//! ```
//!
//!   size 只对普通文件取 `st_size`；position 只对普通文件取 `lseek(fd, 0, SEEK_CUR)`（失败即无值）；
//!   blockSize 取正的 `st_blksize`。`fstat` 失败返回负分类码。
//! - `i32 koven.stream.is_terminal(i32 fd)`：`isatty` 非零返回 1，否则 0。

use super::directory::STAT_SIZE;
use super::*;

/// EOF：本次读取没有字节；Koven 侧据此返回 `Ok(null)`（与 `read_line` 同码）。
const END_OF_INPUT: i32 = -7;
/// 打开的是目录；Koven 侧归为 Other。
const IS_DIRECTORY: i32 = -11;
/// 单次读取缓冲的上限；更大的 `maxBytes` 只是允许短读。
pub(super) const CHUNK_LIMIT: u64 = 1 << 20;
const ST_BLKSIZE_OFFSET: u64 = std::mem::offset_of!(libc::stat, st_blksize) as u64;
const BLKSIZE_BITS: u32 = (std::mem::size_of::<libc::blksize_t>() * 8) as u32;
/// 标准流信息句柄的数据字节数。
const INFO_BYTES: u64 = 32;

impl<'ctx> Natives<'ctx> {
    pub(super) fn declare_fstat(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        declare(
            llvm,
            "fstat",
            self.int
                .fn_type(&[self.int.into(), self.pointer.into()], false),
        )
    }

    /// 把 `data`（`size` 字节）包成 `{ i64 size, ptr data }` 句柄并返回其地址；句柄分配失败时
    /// 释放 `data` 并返回 [`ALLOCATION_FAILED`]。
    pub(super) fn return_buffer_handle(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        data: PointerValue<'ctx>,
        size: IntValue<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let block = |name| self.context.append_basic_block(function, name);
        let handle = self
            .call(
                b,
                self.malloc,
                &[self.size.const_int(16, false).into()],
                "handle",
            )?
            .into_pointer_value();
        let no_handle = block("no_handle");
        let store = block("store_handle");
        b.build_conditional_branch(b.build_is_null(handle, "handle_failed")?, no_handle, store)?;
        b.position_at_end(no_handle);
        self.call_void(b, self.free, &[data.into()])?;
        b.build_return(Some(&self.long.const_int(ALLOCATION_FAILED as u64, true)))?;
        b.position_at_end(store);
        b.build_store(handle, size)?;
        b.build_store(self.data_slot(b, handle)?, data)?;
        let address = b.build_ptr_to_int(handle, self.long, "handle_address")?;
        b.build_return(Some(&address))?;
        Ok(())
    }

    pub(super) fn return_status(
        &self,
        b: &Builder<'ctx>,
        status: IntValue<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let wide = b.build_int_s_extend(status, self.long, "status_long")?;
        b.build_return(Some(&wide))?;
        Ok(())
    }

    pub(super) fn define_source_open(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (long, size, pointer) = (self.long, self.size, self.pointer);
        let fstat = self.declare_fstat(llvm)?;
        let function = self.function(
            llvm,
            "koven.file.source_open",
            long.fn_type(&[pointer.into(), size.into()], false),
        );
        let path = function
            .get_nth_param(0)
            .expect("path")
            .into_pointer_value();
        let path_length = function
            .get_nth_param(1)
            .expect("path length")
            .into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let out_of_memory = block("out_of_memory");
        b.position_at_end(entry);
        let stat_buffer =
            b.build_alloca(long.array_type(STAT_SIZE.div_ceil(8) as u32), "stat_buffer")?;
        let ret = |b: &Builder<'ctx>, status: IntValue<'ctx>| self.return_status(b, status);
        let c_path = self.c_path(b, function, path, path_length, out_of_memory)?;
        let descriptor = self.open_path(b, function, c_path, libc::O_RDONLY, &ret)?;
        // fstat 只看已打开的同一描述符，不与路径竞争；失败时先分类再关闭。
        let stat_failed = block("stat_failed");
        let examined = block("examined");
        let directory = block("directory");
        let opened = block("opened");
        let stat_status = self
            .call(
                b,
                fstat,
                &[descriptor.into(), stat_buffer.into()],
                "stat_status",
            )?
            .into_int_value();
        let stat_error = b.build_int_compare(
            IntPredicate::NE,
            stat_status,
            self.constant(0),
            "stat_error",
        )?;
        b.build_conditional_branch(stat_error, stat_failed, examined)?;
        b.position_at_end(stat_failed);
        let status = self.classify(b, self.errno_value(b)?)?;
        self.call(b, self.close, &[descriptor.into()], "close_after_stat")?;
        ret(b, status)?;
        b.position_at_end(examined);
        let format = self.stat_format(b, stat_buffer)?;
        let is_directory = b.build_int_compare(
            IntPredicate::EQ,
            format,
            format.get_type().const_int(libc::S_IFDIR as u64, false),
            "is_directory",
        )?;
        b.build_conditional_branch(is_directory, directory, opened)?;
        b.position_at_end(directory);
        self.call(b, self.close, &[descriptor.into()], "close_directory")?;
        ret(b, self.constant(IS_DIRECTORY))?;
        b.position_at_end(opened);
        let wide = b.build_int_s_extend(descriptor, long, "descriptor_long")?;
        b.build_return(Some(&wide))?;
        b.position_at_end(out_of_memory);
        ret(b, self.constant(ALLOCATION_FAILED))?;
        Ok(function)
    }

    pub(super) fn define_read_chunk(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size) = (self.int, self.long, self.size);
        let function = self.function(
            llvm,
            "koven.file.read_chunk",
            long.fn_type(&[long.into(), int.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let limit = function.get_nth_param(1).expect("limit").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let no_buffer = block("no_buffer");
        let attempt = block("read_attempt");
        let got = block("read_some");
        let no_progress = block("read_no_progress");
        let read_errno = block("read_errno");
        let read_failed = block("read_failed");
        let eof = block("eof");
        b.position_at_end(entry);
        let descriptor = b.build_int_truncate(descriptor, int, "fd")?;
        let limit = b.build_int_z_extend(limit, size, "limit")?;
        let cap = size.const_int(CHUNK_LIMIT, false);
        let capacity = b
            .build_select(
                b.build_int_compare(IntPredicate::ULT, limit, cap, "small")?,
                limit,
                cap,
                "capacity",
            )?
            .into_int_value();
        let buffer = self
            .call(b, self.malloc, &[capacity.into()], "buffer")?
            .into_pointer_value();
        b.build_conditional_branch(
            b.build_is_null(buffer, "buffer_failed")?,
            no_buffer,
            attempt,
        )?;
        b.position_at_end(no_buffer);
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;

        b.position_at_end(attempt);
        let count = self
            .call(
                b,
                self.read,
                &[descriptor.into(), buffer.into(), capacity.into()],
                "count",
            )?
            .into_int_value();
        let positive =
            b.build_int_compare(IntPredicate::SGT, count, size.const_zero(), "positive")?;
        b.build_conditional_branch(positive, got, no_progress)?;

        b.position_at_end(no_progress);
        let failed = b.build_int_compare(IntPredicate::SLT, count, size.const_zero(), "failed")?;
        b.build_conditional_branch(failed, read_errno, eof)?;
        b.position_at_end(read_errno);
        let errno = self.errno_value(b)?;
        let interrupted =
            b.build_int_compare(IntPredicate::EQ, errno, self.constant(libc::EINTR), "eintr")?;
        b.build_conditional_branch(interrupted, attempt, read_failed)?;
        b.position_at_end(read_failed);
        let status = self.classify(b, errno)?;
        self.call_void(b, self.free, &[buffer.into()])?;
        self.return_status(b, status)?;

        b.position_at_end(eof);
        self.call_void(b, self.free, &[buffer.into()])?;
        self.return_status(b, self.constant(END_OF_INPUT))?;

        // 短读时把缓冲缩到实际字节数；缩小失败保留原缓冲（仍然有效）。
        b.position_at_end(got);
        let short = b.build_int_compare(IntPredicate::ULT, count, capacity, "short")?;
        let shrink = block("shrink");
        let deliver = block("deliver");
        b.build_conditional_branch(short, shrink, deliver)?;
        b.position_at_end(shrink);
        let shrunk = self
            .call(b, self.realloc, &[buffer.into(), count.into()], "shrunk")?
            .into_pointer_value();
        let kept = b
            .build_select(
                b.build_is_null(shrunk, "shrink_failed")?,
                buffer,
                shrunk,
                "kept",
            )?
            .into_pointer_value();
        b.build_unconditional_branch(deliver)?;
        b.position_at_end(deliver);
        let data = b.build_phi(self.pointer, "data")?;
        data.add_incoming(&[(&buffer, got), (&kept, shrink)]);
        self.return_buffer_handle(
            b,
            function,
            data.as_basic_value().into_pointer_value(),
            count,
        )?;
        Ok(function)
    }

    /// STD-B2：`i64 koven.file.read_chunk_at(i64 fd, i64 offset, i32 limit)`：使用 POSIX `pread`
    /// 在指定偏移读取一次，不改变顺序读偏移；EINTR 重试，EOF 返回 [`END_OF_INPUT`]，
    /// 失败返回负分类码（含 `ESPIPE` -> `NOT_SEEKABLE`）。调用方保证 `offset >= 0 && limit > 0`。
    pub(super) fn define_read_chunk_at(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let pread = declare(
            llvm,
            "pread",
            size.fn_type(
                &[int.into(), pointer.into(), size.into(), long.into()],
                false,
            ),
        )?;
        let function = self.function(
            llvm,
            "koven.file.read_chunk_at",
            long.fn_type(&[long.into(), long.into(), int.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let offset = function.get_nth_param(1).expect("offset").into_int_value();
        let limit = function.get_nth_param(2).expect("limit").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let no_buffer = block("no_buffer");
        let attempt = block("pread_attempt");
        let got = block("pread_some");
        let no_progress = block("pread_no_progress");
        let read_errno = block("pread_errno");
        let read_failed = block("pread_failed");
        let eof = block("eof");
        b.position_at_end(entry);
        let descriptor = b.build_int_truncate(descriptor, int, "fd")?;
        let limit = b.build_int_z_extend(limit, size, "limit")?;
        let cap = size.const_int(CHUNK_LIMIT, false);
        let capacity = b
            .build_select(
                b.build_int_compare(IntPredicate::ULT, limit, cap, "small")?,
                limit,
                cap,
                "capacity",
            )?
            .into_int_value();
        // offset + 读取长度不越过 Long 上限（否则宿主报 EINVAL）；offset 为上限时以 0 字节询问宿主，
        // 可定位对象得到 EOF，不可定位对象仍得到 ESPIPE。
        let room = b.build_int_sub(long.const_int(i64::MAX as u64, false), offset, "room")?;
        let room = b.build_int_truncate_or_bit_cast(room, size, "room_size")?;
        let request = b
            .build_select(
                b.build_int_compare(IntPredicate::ULT, room, capacity, "near_limit")?,
                room,
                capacity,
                "request",
            )?
            .into_int_value();
        let buffer = self
            .call(b, self.malloc, &[capacity.into()], "buffer")?
            .into_pointer_value();
        b.build_conditional_branch(
            b.build_is_null(buffer, "buffer_failed")?,
            no_buffer,
            attempt,
        )?;
        b.position_at_end(no_buffer);
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;

        b.position_at_end(attempt);
        let count = self
            .call(
                b,
                pread,
                &[
                    descriptor.into(),
                    buffer.into(),
                    request.into(),
                    offset.into(),
                ],
                "count",
            )?
            .into_int_value();
        let positive =
            b.build_int_compare(IntPredicate::SGT, count, size.const_zero(), "positive")?;
        b.build_conditional_branch(positive, got, no_progress)?;

        b.position_at_end(no_progress);
        let failed = b.build_int_compare(IntPredicate::SLT, count, size.const_zero(), "failed")?;
        b.build_conditional_branch(failed, read_errno, eof)?;
        b.position_at_end(read_errno);
        let errno = self.errno_value(b)?;
        let interrupted =
            b.build_int_compare(IntPredicate::EQ, errno, self.constant(libc::EINTR), "eintr")?;
        b.build_conditional_branch(interrupted, attempt, read_failed)?;
        b.position_at_end(read_failed);
        let status = self.classify(b, errno)?;
        self.call_void(b, self.free, &[buffer.into()])?;
        self.return_status(b, status)?;

        b.position_at_end(eof);
        self.call_void(b, self.free, &[buffer.into()])?;
        self.return_status(b, self.constant(END_OF_INPUT))?;

        b.position_at_end(got);
        let short = b.build_int_compare(IntPredicate::ULT, count, capacity, "short")?;
        let shrink = block("shrink");
        let deliver = block("deliver");
        b.build_conditional_branch(short, shrink, deliver)?;
        b.position_at_end(shrink);
        let shrunk = self
            .call(b, self.realloc, &[buffer.into(), count.into()], "shrunk")?
            .into_pointer_value();
        let kept = b
            .build_select(
                b.build_is_null(shrunk, "shrink_failed")?,
                buffer,
                shrunk,
                "kept",
            )?
            .into_pointer_value();
        b.build_unconditional_branch(deliver)?;
        b.position_at_end(deliver);
        let data = b.build_phi(self.pointer, "data")?;
        data.add_incoming(&[(&buffer, got), (&kept, shrink)]);
        self.return_buffer_handle(
            b,
            function,
            data.as_basic_value().into_pointer_value(),
            count,
        )?;
        Ok(function)
    }

    pub(super) fn define_stream_info(
        &self,
        llvm: &LlvmModule<'ctx>,
        is_terminal: FunctionValue<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size) = (self.int, self.long, self.size);
        let i8 = self.context.i8_type();
        let fstat = self.declare_fstat(llvm)?;
        let lseek = declare(
            llvm,
            "lseek",
            long.fn_type(&[int.into(), long.into(), int.into()], false),
        )?;
        let function = self.function(
            llvm,
            "koven.stream.info",
            long.fn_type(&[int.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let stat_failed = block("stat_failed");
        let examined = block("examined");
        let no_buffer = block("no_buffer");
        let fill = block("fill");
        b.position_at_end(entry);
        let stat_buffer =
            b.build_alloca(long.array_type(STAT_SIZE.div_ceil(8) as u32), "stat_buffer")?;
        let stat_status = self
            .call(
                b,
                fstat,
                &[descriptor.into(), stat_buffer.into()],
                "stat_status",
            )?
            .into_int_value();
        let stat_error = b.build_int_compare(
            IntPredicate::NE,
            stat_status,
            self.constant(0),
            "stat_error",
        )?;
        b.build_conditional_branch(stat_error, stat_failed, examined)?;
        b.position_at_end(stat_failed);
        let status = self.classify(b, self.errno_value(b)?)?;
        self.return_status(b, status)?;

        b.position_at_end(examined);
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
        let terminal = self
            .call(b, is_terminal, &[descriptor.into()], "terminal")?
            .into_int_value();
        let terminal = b.build_int_compare(IntPredicate::NE, terminal, self.constant(0), "tty")?;
        let pick = |condition: IntValue<'ctx>, code: u64, rest: IntValue<'ctx>, name: &str| {
            b.build_select(condition, i8.const_int(code, false), rest, name)
                .map(|value| value.into_int_value())
        };
        let kind = i8.const_int(6, false);
        let kind = pick(is(libc::S_IFSOCK, "socket")?, 5, kind, "kind_socket")?;
        let character = pick(terminal, 3, i8.const_int(4, false), "character")?;
        let kind = b
            .build_select(is(libc::S_IFCHR, "chr")?, character, kind, "kind_chr")?
            .into_int_value();
        let kind = pick(is(libc::S_IFIFO, "fifo")?, 2, kind, "kind_fifo")?;
        let kind = pick(is(libc::S_IFDIR, "dir")?, 1, kind, "kind_dir")?;
        let kind = pick(regular, 0, kind, "kind")?;
        let file_size = self.stat_file_size(b, stat_buffer)?;
        // 同 Directory.list：负的 st_size 不可信，视为没有大小，不交给 Koven 侧解码。
        let has_size = b.build_and(
            regular,
            b.build_int_compare(IntPredicate::SGE, file_size, long.const_zero(), "size_ok")?,
            "has_size",
        )?;
        // position 只对普通文件查询；lseek 失败（-1）即无值。
        let position = self
            .call(
                b,
                lseek,
                &[
                    descriptor.into(),
                    long.const_zero().into(),
                    self.constant(libc::SEEK_CUR).into(),
                ],
                "position",
            )?
            .into_int_value();
        let has_position = b.build_and(
            regular,
            b.build_int_compare(IntPredicate::SGE, position, long.const_zero(), "seekable")?,
            "has_position",
        )?;
        // SAFETY: stat_buffer holds a full libc::stat; st_blksize lies at its libc-defined offset.
        let blksize_address = unsafe {
            b.build_in_bounds_gep(
                i8,
                stat_buffer,
                &[size.const_int(ST_BLKSIZE_OFFSET, false)],
                "blksize_address",
            )?
        };
        // blksize_t 的宽度随宿主而定（x86_64 Linux 为 64 位，aarch64 Linux 与 Darwin 为 32 位）。
        let blksize_type = if BLKSIZE_BITS == 32 {
            self.context.i32_type()
        } else {
            self.context.i64_type()
        };
        let block_size = b
            .build_load(blksize_type, blksize_address, "blksize")?
            .into_int_value();
        let block_size = b.build_int_s_extend_or_bit_cast(block_size, long, "blksize_long")?;
        let has_block_size = b.build_int_compare(
            IntPredicate::SGT,
            block_size,
            long.const_zero(),
            "has_blksize",
        )?;
        let flag = |condition: IntValue<'ctx>, bit: u64, name: &str| {
            b.build_select(condition, i8.const_int(bit, false), i8.const_zero(), name)
                .map(|value| value.into_int_value())
        };
        let flags = b.build_or(
            b.build_or(
                flag(has_size, 1, "size_flag")?,
                flag(has_position, 2, "position_flag")?,
                "flags_low",
            )?,
            flag(has_block_size, 4, "blksize_flag")?,
            "flags",
        )?;
        let keep = |condition: IntValue<'ctx>, value: IntValue<'ctx>, name: &str| {
            b.build_select(condition, value, long.const_zero(), name)
                .map(|value| value.into_int_value())
        };
        let fields = [
            keep(has_size, file_size, "size_field")?,
            keep(has_position, position, "position_field")?,
            keep(has_block_size, block_size, "blksize_field")?,
        ];
        let data = self
            .call(
                b,
                self.malloc,
                &[size.const_int(INFO_BYTES, false).into()],
                "info",
            )?
            .into_pointer_value();
        b.build_conditional_branch(b.build_is_null(data, "info_failed")?, no_buffer, fill)?;
        b.position_at_end(no_buffer);
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;
        b.position_at_end(fill);
        b.build_store(data, kind)?;
        // SAFETY: data holds INFO_BYTES bytes; offsets 1 and 8/16/24 (i64, 8-byte aligned) are in bounds.
        let flag_slot =
            unsafe { b.build_in_bounds_gep(i8, data, &[size.const_int(1, false)], "flag_slot")? };
        b.build_store(flag_slot, flags)?;
        for (index, field) in fields.into_iter().enumerate() {
            let offset = 8 * (index as u64 + 1);
            // SAFETY: see above; each field occupies 8 bytes inside the INFO_BYTES allocation.
            let slot = unsafe {
                b.build_in_bounds_gep(i8, data, &[size.const_int(offset, false)], "field_slot")?
            };
            b.build_store(slot, field)?;
        }
        self.return_buffer_handle(b, function, data, size.const_int(INFO_BYTES, false))?;
        Ok(function)
    }

    pub(super) fn define_stream_is_terminal(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let int = self.int;
        let isatty = declare(llvm, "isatty", int.fn_type(&[int.into()], false))?;
        let function = self.function(
            llvm,
            "koven.stream.is_terminal",
            int.fn_type(&[int.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let b = &self.context.create_builder();
        b.position_at_end(self.context.append_basic_block(function, "entry"));
        let answer = self
            .call(b, isatty, &[descriptor.into()], "isatty")?
            .into_int_value();
        let terminal =
            b.build_int_compare(IntPredicate::NE, answer, self.constant(0), "terminal")?;
        let result = b.build_int_z_extend(terminal, int, "terminal_int")?;
        b.build_return(Some(&result))?;
        Ok(function)
    }

    /// SYS-TERM：`i64 koven.stream.terminal_size(i32 fd)`：调用 `ioctl(fd, TIOCGWINSZ, &ws)`（EINTR 重试）。
    /// 正行列时返回 `(rows << 32) | cols`；非终端（ENOTTY/EINVAL/EOPNOTSUPP）或零尺寸返回 0；
    /// 其余失败返回 `classify(errno)`。
    pub(super) fn define_stream_terminal_size(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size) = (self.int, self.long, self.size);
        let i16_ty = self.context.i16_type();
        // ioctl(int, unsigned long, ...) is variadic; on macOS arm64, varargs are passed on the stack.
        let ioctl = declare(llvm, "ioctl", int.fn_type(&[int.into(), size.into()], true))?;
        let function = self.function(
            llvm,
            "koven.stream.terminal_size",
            long.fn_type(&[int.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let attempt = block("ioctl_attempt");
        let ok = block("ioctl_ok");
        let failed = block("ioctl_failed");
        let non_tty = block("non_tty");
        let other_err = block("other_err");

        b.position_at_end(entry);
        // struct winsize { u16 ws_row, ws_col, ws_xpixel, ws_ypixel; }
        let ws = b.build_alloca(i16_ty.array_type(4), "winsize")?;
        b.build_unconditional_branch(attempt)?;

        b.position_at_end(attempt);
        let req = size.const_int(libc::TIOCGWINSZ, false);
        let rc = self
            .call(
                b,
                ioctl,
                &[descriptor.into(), req.into(), ws.into()],
                "ioctl",
            )?
            .into_int_value();
        let is_err = b.build_int_compare(IntPredicate::SLT, rc, self.constant(0), "is_err")?;
        b.build_conditional_branch(is_err, failed, ok)?;

        b.position_at_end(failed);
        let errno = self.errno_value(b)?;
        let is_eintr =
            b.build_int_compare(IntPredicate::EQ, errno, self.constant(libc::EINTR), "eintr")?;
        let retry_check = block("retry_check");
        b.build_conditional_branch(is_eintr, attempt, retry_check)?;

        b.position_at_end(retry_check);
        let is_enotty = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::ENOTTY),
            "enotty",
        )?;
        let is_einval = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::EINVAL),
            "einval",
        )?;
        let is_eopnotsupp = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::EOPNOTSUPP),
            "eopnotsupp",
        )?;
        let is_enodev = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::ENODEV),
            "enodev",
        )?;
        let not_tty = b.build_or(
            b.build_or(is_enotty, is_einval, "not_tty_1")?,
            b.build_or(is_eopnotsupp, is_enodev, "not_tty_2")?,
            "not_tty",
        )?;
        b.build_conditional_branch(not_tty, non_tty, other_err)?;

        b.position_at_end(non_tty);
        b.build_return(Some(&long.const_zero()))?;

        b.position_at_end(other_err);
        let status = self.classify(b, errno)?;
        self.return_status(b, status)?;

        b.position_at_end(ok);
        // SAFETY: ws holds 4 i16 values; index 0 is ws_row and index 1 is ws_col.
        let row_ptr = unsafe { b.build_in_bounds_gep(i16_ty, ws, &[self.constant(0)], "row_ptr")? };
        let col_ptr = unsafe { b.build_in_bounds_gep(i16_ty, ws, &[self.constant(1)], "col_ptr")? };
        let rows = b.build_load(i16_ty, row_ptr, "ws_row")?.into_int_value();
        let cols = b.build_load(i16_ty, col_ptr, "ws_col")?.into_int_value();
        let rows_long = b.build_int_z_extend(rows, long, "rows_long")?;
        let cols_long = b.build_int_z_extend(cols, long, "cols_long")?;
        let rows_pos =
            b.build_int_compare(IntPredicate::SGT, rows_long, long.const_zero(), "rows_pos")?;
        let cols_pos =
            b.build_int_compare(IntPredicate::SGT, cols_long, long.const_zero(), "cols_pos")?;
        let valid = b.build_and(rows_pos, cols_pos, "valid_size")?;
        let packed = b.build_or(
            b.build_left_shift(rows_long, long.const_int(32, false), "rows_hi")?,
            cols_long,
            "packed",
        )?;
        let result = b
            .build_select(valid, packed, long.const_zero(), "result")?
            .into_int_value();
        b.build_return(Some(&result))?;
        Ok(function)
    }

    /// SPEC-1594：`i64 koven.system.getenv(ptr name, i64 name_length)`：复制为 C 字符串后 `getenv`，
    /// 值复制进同布局句柄；不存在返回 [`END_OF_INPUT`]，分配失败返回 [`ALLOCATION_FAILED`]。
    /// Koven 侧已拒绝空名、`=` 与 NUL；runtime 不修改环境。
    pub(super) fn define_environment_read(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (long, size, pointer) = (self.long, self.size, self.pointer);
        let getenv = declare(llvm, "getenv", pointer.fn_type(&[pointer.into()], false))?;
        let strlen = declare(llvm, "strlen", size.fn_type(&[pointer.into()], false))?;
        let function = self.function(
            llvm,
            "koven.system.getenv",
            long.fn_type(&[pointer.into(), size.into()], false),
        );
        let name = function
            .get_nth_param(0)
            .expect("name")
            .into_pointer_value();
        let name_length = function.get_nth_param(1).expect("length").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let out_of_memory = block("out_of_memory");
        let missing = block("missing");
        let present = block("present");
        let copy_failed = block("copy_failed");
        let copy = block("copy");
        b.position_at_end(entry);
        let c_name = self.c_path(b, function, name, name_length, out_of_memory)?;
        let value = self
            .call(b, getenv, &[c_name.into()], "value")?
            .into_pointer_value();
        self.call_void(b, self.free, &[c_name.into()])?;
        b.build_conditional_branch(b.build_is_null(value, "absent")?, missing, present)?;
        b.position_at_end(missing);
        self.return_status(b, self.constant(END_OF_INPUT))?;
        b.position_at_end(present);
        let length = self
            .call(b, strlen, &[value.into()], "value_length")?
            .into_int_value();
        // 空值也分配至少 1 字节，使句柄的数据指针非空。
        let allocation = b.build_int_add(length, size.const_int(1, false), "allocation")?;
        let data = self
            .call(b, self.malloc, &[allocation.into()], "value_copy")?
            .into_pointer_value();
        b.build_conditional_branch(b.build_is_null(data, "copy_null")?, copy_failed, copy)?;
        b.position_at_end(copy_failed);
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;
        b.position_at_end(copy);
        self.call(
            b,
            self.memcpy,
            &[data.into(), value.into(), length.into()],
            "copy_value",
        )?;
        self.return_buffer_handle(b, function, data, length)?;
        b.position_at_end(out_of_memory);
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;
        Ok(function)
    }

    /// SYS-OTHER：`i64 koven.file.read_link(ptr path, i64 path_length)`：倍增缓冲读取符号链接原始目标，
    /// 初始 256 字节、上限 65536 字节（仍被截断则返回 [`HOST_LIMIT`]）。成功返回同布局句柄
    /// `{ i64 size, ptr data }`，失败返回负分类码并在所有退出路径释放 `c_path`。
    pub(super) fn define_read_link(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        const INITIAL_LINK_CAPACITY: u64 = 256;
        const MAX_LINK_CAPACITY: u64 = 65536;
        let (long, size, pointer) = (self.long, self.size, self.pointer);
        let readlink = declare(
            llvm,
            "readlink",
            size.fn_type(&[pointer.into(), pointer.into(), size.into()], false),
        )?;
        let function = self.function(
            llvm,
            "koven.file.read_link",
            long.fn_type(&[pointer.into(), size.into()], false),
        );
        let path = function
            .get_nth_param(0)
            .expect("path")
            .into_pointer_value();
        let path_length = function
            .get_nth_param(1)
            .expect("path length")
            .into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let out_of_memory = block("out_of_memory");
        let no_initial_buffer = block("no_initial_buffer");
        let loop_head = block("readlink_loop");
        let non_negative = block("non_negative");
        let failed = block("failed");
        let failed_final = block("failed_final");
        let succeeded = block("succeeded");
        let check_grow = block("check_grow");
        let too_long = block("too_long");
        let grow = block("grow");
        let no_grow_buffer = block("no_grow_buffer");

        b.position_at_end(entry);
        let c_path = self.c_path(b, function, path, path_length, out_of_memory)?;
        let initial_cap = size.const_int(INITIAL_LINK_CAPACITY, false);
        let initial_buf = self
            .call(b, self.malloc, &[initial_cap.into()], "link_buffer")?
            .into_pointer_value();
        let initial_origin = b.get_insert_block().expect("insert block");
        b.build_conditional_branch(
            b.build_is_null(initial_buf, "initial_null")?,
            no_initial_buffer,
            loop_head,
        )?;

        b.position_at_end(no_initial_buffer);
        self.call_void(b, self.free, &[c_path.into()])?;
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;

        b.position_at_end(loop_head);
        let buf = b.build_phi(pointer, "buf")?;
        let cap = b.build_phi(size, "cap")?;
        buf.add_incoming(&[(&initial_buf, initial_origin)]);
        cap.add_incoming(&[(&initial_cap, initial_origin)]);
        let buf_value = buf.as_basic_value().into_pointer_value();
        let cap_value = cap.as_basic_value().into_int_value();
        let count = self
            .call(
                b,
                readlink,
                &[c_path.into(), buf_value.into(), cap_value.into()],
                "count",
            )?
            .into_int_value();
        let is_error = b.build_int_compare(IntPredicate::SLT, count, size.const_zero(), "err")?;
        b.build_conditional_branch(is_error, failed, non_negative)?;

        b.position_at_end(failed);
        let errno = self.errno_value(b)?;
        let interrupted =
            b.build_int_compare(IntPredicate::EQ, errno, self.constant(libc::EINTR), "eintr")?;
        buf.add_incoming(&[(&buf_value, failed)]);
        cap.add_incoming(&[(&cap_value, failed)]);
        b.build_conditional_branch(interrupted, loop_head, failed_final)?;

        b.position_at_end(failed_final);
        let status = self.classify(b, errno)?;
        self.call_void(b, self.free, &[c_path.into()])?;
        self.call_void(b, self.free, &[buf_value.into()])?;
        self.return_status(b, status)?;

        b.position_at_end(non_negative);
        let complete = b.build_int_compare(IntPredicate::SLT, count, cap_value, "complete")?;
        b.build_conditional_branch(complete, succeeded, check_grow)?;

        b.position_at_end(check_grow);
        let at_limit = b.build_int_compare(
            IntPredicate::UGE,
            cap_value,
            size.const_int(MAX_LINK_CAPACITY, false),
            "at_limit",
        )?;
        b.build_conditional_branch(at_limit, too_long, grow)?;

        b.position_at_end(too_long);
        self.call_void(b, self.free, &[c_path.into()])?;
        self.call_void(b, self.free, &[buf_value.into()])?;
        self.return_status(b, self.constant(HOST_LIMIT))?;

        b.position_at_end(grow);
        self.call_void(b, self.free, &[buf_value.into()])?;
        let next_cap = b.build_int_mul(cap_value, size.const_int(2, false), "next_cap")?;
        let next_buf = self
            .call(b, self.malloc, &[next_cap.into()], "next_buf")?
            .into_pointer_value();
        buf.add_incoming(&[(&next_buf, grow)]);
        cap.add_incoming(&[(&next_cap, grow)]);
        b.build_conditional_branch(
            b.build_is_null(next_buf, "grow_null")?,
            no_grow_buffer,
            loop_head,
        )?;

        b.position_at_end(no_grow_buffer);
        self.call_void(b, self.free, &[c_path.into()])?;
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;

        b.position_at_end(succeeded);
        self.call_void(b, self.free, &[c_path.into()])?;
        self.return_buffer_handle(b, function, buf_value, count)?;

        b.position_at_end(out_of_memory);
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;
        Ok(function)
    }
}
