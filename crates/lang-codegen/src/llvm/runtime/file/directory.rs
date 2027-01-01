//! SPEC-0965：`koven.io.Directory.list` 的宿主 helper（Guide 13 同步 IO 与资源责任）。
//!
//! `opendir` 后逐条 `readdir`，跳过 `.`／`..`，以 `fstatat(…, AT_SYMLINK_NOFOLLOW)` 读取元信息
//! （不跟随链接），把条目打包进与 `load` 同布局的句柄 `{ i64 size, ptr data }`：
//!
//! ```text
//! 记录 0 … 记录 n-1 | offset 0 … offset n-1（u32 LE） | n（u32 LE）
//! 记录 = kind u8（0 File、1 Directory、2 Symlink、3 Other）[仅 File：size i64 LE] 名字字节
//! ```
//!
//! Koven 侧（`koven/io/file.ko`）经 `size`/`byte`/`release` 解包。失败返回负码：宿主错误按
//! `classify`，-4 条目数超过上限，-6 分配失败，-8 负的 st_size，-9 打包结果超过 Int 上限。
//! 任一失败先 `closedir`（结果丢弃，保留操作错误）再释放缓冲；操作成功而 `closedir` 失败时
//! 返回关闭错误；`closedir` 不重试。`dirent`／`stat` 的字段偏移取自宿主 `libc` 定义。

use inkwell::types::StructType;

use super::*;

/// 宿主报告负的普通文件大小；Koven 侧归为 Other。
const NEGATIVE_SIZE: i32 = -8;
/// 打包结果超过 Int 上限字节，`size` 原语无法表示；Koven 侧归为 LimitExceeded。
const LISTING_TOO_LARGE: i32 = -9;
/// 打包缓冲的初始容量；随后倍增。
const DIRECTORY_INITIAL_CAPACITY: u64 = 256;
const DOT: u64 = b'.' as u64;
const D_NAME_OFFSET: u64 = std::mem::offset_of!(libc::dirent, d_name) as u64;
const ST_MODE_OFFSET: u64 = std::mem::offset_of!(libc::stat, st_mode) as u64;
const ST_SIZE_OFFSET: u64 = std::mem::offset_of!(libc::stat, st_size) as u64;
pub(super) const STAT_SIZE: usize = std::mem::size_of::<libc::stat>();
pub(super) const MODE_BITS: u32 = (std::mem::size_of::<libc::mode_t>() * 8) as u32;
const _: () = assert!(std::mem::size_of::<libc::off_t>() == 8);

/// `directory.rs` 内部使用的 libc 声明与可增长缓冲类型 `{ ptr data, i64 len, i64 cap }`。
struct DirectoryNatives<'ctx> {
    vector: StructType<'ctx>,
    push: FunctionValue<'ctx>,
    opendir: FunctionValue<'ctx>,
    readdir: FunctionValue<'ctx>,
    closedir: FunctionValue<'ctx>,
    dirfd: FunctionValue<'ctx>,
    fstatat: FunctionValue<'ctx>,
    strlen: FunctionValue<'ctx>,
}

impl<'ctx> Natives<'ctx> {
    pub(super) fn stat_format(
        &self,
        b: &Builder<'ctx>,
        stat_buffer: PointerValue<'ctx>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let (i8, size) = (self.context.i8_type(), self.size);
        // mode_t 在 Darwin 为 16 位、在 Linux 为 32 位。
        let mode_type = if MODE_BITS == 16 {
            self.context.i16_type()
        } else {
            self.context.i32_type()
        };
        // SAFETY: stat_buffer holds a full libc::stat; st_mode lies at its libc-defined offset.
        let mode_address = unsafe {
            b.build_in_bounds_gep(
                i8,
                stat_buffer,
                &[size.const_int(ST_MODE_OFFSET, false)],
                "mode_address",
            )?
        };
        let mode = b
            .build_load(mode_type, mode_address, "mode")?
            .into_int_value();
        let format = b.build_and(
            mode,
            mode_type.const_int(libc::S_IFMT as u64, false),
            "format",
        )?;
        Ok(format)
    }

    pub(super) fn stat_file_size(
        &self,
        b: &Builder<'ctx>,
        stat_buffer: PointerValue<'ctx>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let (i8, size, long) = (self.context.i8_type(), self.size, self.long);
        // SAFETY: stat_buffer holds a full libc::stat; st_size lies at its libc-defined offset.
        let size_address = unsafe {
            b.build_in_bounds_gep(
                i8,
                stat_buffer,
                &[size.const_int(ST_SIZE_OFFSET, false)],
                "size_address",
            )?
        };
        let file_size = b
            .build_load(long, size_address, "file_size")?
            .into_int_value();
        Ok(file_size)
    }

    /// `i64 koven.directory.load(ptr path, i64 path_length, i32 limit)`；调用方保证 `limit >= 0`。
    pub(super) fn define_directory(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let vector = self
            .context
            .struct_type(&[pointer.into(), size.into(), size.into()], false);
        let natives = DirectoryNatives {
            vector,
            push: self.define_directory_push(llvm, vector)?,
            opendir: declare(llvm, "opendir", pointer.fn_type(&[pointer.into()], false))?,
            readdir: declare(llvm, "readdir", pointer.fn_type(&[pointer.into()], false))?,
            closedir: declare(llvm, "closedir", int.fn_type(&[pointer.into()], false))?,
            dirfd: declare(llvm, "dirfd", int.fn_type(&[pointer.into()], false))?,
            fstatat: declare(
                llvm,
                "fstatat",
                int.fn_type(
                    &[int.into(), pointer.into(), pointer.into(), int.into()],
                    false,
                ),
            )?,
            strlen: declare(llvm, "strlen", size.fn_type(&[pointer.into()], false))?,
        };
        let function = self.function(
            llvm,
            "koven.directory.load",
            long.fn_type(&[pointer.into(), size.into(), int.into()], false),
        );
        let path = function
            .get_nth_param(0)
            .expect("path")
            .into_pointer_value();
        let path_length = function.get_nth_param(1).expect("length").into_int_value();
        let limit = function.get_nth_param(2).expect("limit").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let ret = |b: &Builder<'ctx>, status: IntValue<'ctx>| -> Result<(), LlvmAdapterError> {
            let wide = b.build_int_s_extend(status, long, "status")?;
            b.build_return(Some(&wide))?;
            Ok(())
        };

        // 所有栈槽都在入口块分配一次，循环内只读写。
        let entry = block("entry");
        b.position_at_end(entry);
        let i8 = self.context.i8_type();
        let records = b.build_alloca(vector, "records")?;
        let offsets = b.build_alloca(vector, "offsets")?;
        b.build_store(records, vector.const_zero())?;
        b.build_store(offsets, vector.const_zero())?;
        let stat_buffer =
            b.build_alloca(long.array_type(STAT_SIZE.div_ceil(8) as u32), "stat_buffer")?;
        let word = b.build_alloca(int, "word")?;
        let wide = b.build_alloca(long, "wide")?;
        let kind_byte = b.build_alloca(i8, "kind_byte")?;
        let count = b.build_alloca(int, "count")?;
        b.build_store(count, int.const_zero())?;
        let status_slot = b.build_alloca(int, "status_slot")?;

        let out_of_memory = block("out_of_memory");
        let c_path = self.c_path(b, function, path, path_length, out_of_memory)?;

        // opendir，EINTR 重试；失败时释放 C 路径并按分类返回。
        let open_attempt = block("open_attempt");
        let open_errno = block("open_errno");
        let open_failed = block("open_failed");
        let opened = block("opened");
        b.build_unconditional_branch(open_attempt)?;
        b.position_at_end(open_attempt);
        let directory = self
            .call(b, natives.opendir, &[c_path.into()], "directory")?
            .into_pointer_value();
        b.build_conditional_branch(b.build_is_null(directory, "open_null")?, open_errno, opened)?;
        b.position_at_end(open_errno);
        let errno = self.errno_value(b)?;
        let interrupted = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::EINTR),
            "open_eintr",
        )?;
        b.build_conditional_branch(interrupted, open_attempt, open_failed)?;
        b.position_at_end(open_failed);
        let status = self.classify(b, errno)?;
        self.call_void(b, self.free, &[c_path.into()])?;
        ret(b, status)?;

        b.position_at_end(opened);
        self.call_void(b, self.free, &[c_path.into()])?;
        let descriptor = self
            .call(b, natives.dirfd, &[directory.into()], "descriptor")?
            .into_int_value();

        // 失败出口：先 closedir（结果丢弃），再释放两块缓冲，返回 status_slot 中的码。
        let fail = block("fail");
        b.position_at_end(fail);
        self.call(
            b,
            natives.closedir,
            &[directory.into()],
            "close_after_error",
        )?;
        self.free_vector(b, &natives, records)?;
        self.free_vector(b, &natives, offsets)?;
        let status = b.build_load(int, status_slot, "status")?.into_int_value();
        ret(b, status)?;
        let fail_with =
            |b: &Builder<'ctx>, status: IntValue<'ctx>| -> Result<(), LlvmAdapterError> {
                b.build_store(status_slot, status)?;
                b.build_unconditional_branch(fail)?;
                Ok(())
            };

        // 读下一条：先清 errno，NULL 且 errno 仍为 0 即枚举结束。
        let next = block("next");
        let ended = block("ended");
        let read_failed = block("read_failed");
        let got = block("got_entry");
        let finish = block("finish");
        b.position_at_end(opened);
        b.build_unconditional_branch(next)?;
        b.position_at_end(next);
        let errno_address = self
            .call(b, self.errno, &[], "errno_address")?
            .into_pointer_value();
        b.build_store(errno_address, int.const_zero())?;
        let entry_pointer = self
            .call(b, natives.readdir, &[directory.into()], "entry")?
            .into_pointer_value();
        b.build_conditional_branch(b.build_is_null(entry_pointer, "end")?, ended, got)?;
        b.position_at_end(ended);
        let errno = self.errno_value(b)?;
        let clean = b.build_int_compare(IntPredicate::EQ, errno, int.const_zero(), "clean")?;
        let read_errno = block("read_errno");
        b.build_conditional_branch(clean, finish, read_errno)?;
        // EINTR 重试同一次读取（Guide 13：EINTR 自动重试）；readdir 失败时流位置未前进。
        b.position_at_end(read_errno);
        let interrupted = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::EINTR),
            "read_eintr",
        )?;
        b.build_conditional_branch(interrupted, next, read_failed)?;
        b.position_at_end(read_failed);
        let status = self.classify(b, errno)?;
        fail_with(b, status)?;

        // 跳过 "." 与 ".."。
        b.position_at_end(got);
        // SAFETY: readdir returned a live dirent; d_name lies at its libc-defined offset.
        let name = unsafe {
            b.build_in_bounds_gep(
                i8,
                entry_pointer,
                &[size.const_int(D_NAME_OFFSET, false)],
                "name",
            )?
        };
        let byte_at = |b: &Builder<'ctx>, index: u64, label: &str| {
            // SAFETY: d_name is NUL-terminated and earlier bytes were non-NUL, so index is in bounds.
            let address =
                unsafe { b.build_in_bounds_gep(i8, name, &[size.const_int(index, false)], label)? };
            Ok::<_, LlvmAdapterError>(b.build_load(i8, address, label)?.into_int_value())
        };
        let second = block("dot_second");
        let third = block("dot_third");
        let take = block("take");
        let first = byte_at(b, 0, "first")?;
        let first_dot = b.build_int_compare(
            IntPredicate::EQ,
            first,
            i8.const_int(DOT, false),
            "first_dot",
        )?;
        b.build_conditional_branch(first_dot, second, take)?;
        b.position_at_end(second);
        let byte = byte_at(b, 1, "second")?;
        let only_dot = b.build_int_compare(IntPredicate::EQ, byte, i8.const_zero(), "only_dot")?;
        let second_is_dot = block("dot_dot");
        b.build_conditional_branch(only_dot, next, second_is_dot)?;
        b.position_at_end(second_is_dot);
        let second_dot = b.build_int_compare(
            IntPredicate::EQ,
            byte,
            i8.const_int(DOT, false),
            "second_dot",
        )?;
        b.build_conditional_branch(second_dot, third, take)?;
        b.position_at_end(third);
        let byte = byte_at(b, 2, "third")?;
        let two_dots = b.build_int_compare(IntPredicate::EQ, byte, i8.const_zero(), "two_dots")?;
        b.build_conditional_branch(two_dots, next, take)?;

        // 已收条目数等于上限时，再出现一个即超限，不再读取其元信息。
        b.position_at_end(take);
        let taken = b.build_load(int, count, "taken")?.into_int_value();
        let full = b.build_int_compare(IntPredicate::EQ, taken, limit, "full")?;
        let over = block("over_limit");
        let stat_attempt = block("stat_attempt");
        b.build_conditional_branch(full, over, stat_attempt)?;
        b.position_at_end(over);
        fail_with(b, self.constant(OVER_LIMIT))?;

        // fstatat 不跟随链接，EINTR 重试；条目消失（ENOENT）等按分类失败。
        b.position_at_end(stat_attempt);
        let stat_errno = block("stat_errno");
        let stat_failed = block("stat_failed");
        let examined = block("examined");
        let stat_status = self
            .call(
                b,
                natives.fstatat,
                &[
                    descriptor.into(),
                    name.into(),
                    stat_buffer.into(),
                    self.constant(libc::AT_SYMLINK_NOFOLLOW).into(),
                ],
                "stat_status",
            )?
            .into_int_value();
        let stat_error = b.build_int_compare(
            IntPredicate::NE,
            stat_status,
            int.const_zero(),
            "stat_error",
        )?;
        b.build_conditional_branch(stat_error, stat_errno, examined)?;
        b.position_at_end(stat_errno);
        let errno = self.errno_value(b)?;
        let interrupted = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::EINTR),
            "stat_eintr",
        )?;
        b.build_conditional_branch(interrupted, stat_attempt, stat_failed)?;
        b.position_at_end(stat_failed);
        let status = self.classify(b, errno)?;
        fail_with(b, status)?;

        // S_IFMT 定 kind：0 File、1 Directory、2 Symlink、3 Other。
        b.position_at_end(examined);
        let format = self.stat_format(b, stat_buffer)?;
        let mode_type = format.get_type();
        let is_format = |bits: libc::mode_t, label: &str| {
            b.build_int_compare(
                IntPredicate::EQ,
                format,
                mode_type.const_int(bits as u64, false),
                label,
            )
        };
        let regular = is_format(libc::S_IFREG, "regular")?;
        let kind = b
            .build_select(
                is_format(libc::S_IFLNK, "symlink")?,
                i8.const_int(2, false),
                i8.const_int(3, false),
                "kind_link",
            )?
            .into_int_value();
        let kind = b
            .build_select(
                is_format(libc::S_IFDIR, "directory")?,
                i8.const_int(1, false),
                kind,
                "kind_dir",
            )?
            .into_int_value();
        let kind = b
            .build_select(regular, i8.const_zero(), kind, "kind")?
            .into_int_value();

        // 记录起点写入偏移表，再写 kind 字节。
        let length_slot = b.build_struct_gep(vector, records, 1, "records_length")?;
        let start = b
            .build_load(size, length_slot, "record_start")?
            .into_int_value();
        b.build_store(word, b.build_int_truncate(start, int, "record_offset")?)?;
        self.push_checked(b, function, &natives, offsets, word, 4, &fail_with)?;
        b.build_store(kind_byte, kind)?;
        self.push_checked(b, function, &natives, records, kind_byte, 1, &fail_with)?;
        let sized = block("sized");
        let named = block("named");
        b.build_conditional_branch(regular, sized, named)?;

        // 只有普通文件写 size；负值无法作为大小发布。
        b.position_at_end(sized);
        let file_size = self.stat_file_size(b, stat_buffer)?;
        let negative =
            b.build_int_compare(IntPredicate::SLT, file_size, long.const_zero(), "negative")?;
        let negative_block = block("negative_size");
        let store_size = block("store_size");
        b.build_conditional_branch(negative, negative_block, store_size)?;
        b.position_at_end(negative_block);
        fail_with(b, self.constant(NEGATIVE_SIZE))?;
        b.position_at_end(store_size);
        b.build_store(wide, file_size)?;
        self.push_checked(b, function, &natives, records, wide, 8, &fail_with)?;
        b.build_unconditional_branch(named)?;

        b.position_at_end(named);
        let name_length = self
            .call(b, natives.strlen, &[name.into()], "name_length")?
            .into_int_value();
        self.push_dynamic(
            b,
            function,
            &natives,
            records,
            name,
            name_length,
            &fail_with,
        )?;
        let incremented = b.build_int_add(taken, int.const_int(1, false), "incremented")?;
        b.build_store(count, incremented)?;
        b.build_unconditional_branch(next)?;

        // 枚举成功：closedir 失败时返回关闭错误；否则附上偏移表与条目数。
        b.position_at_end(finish);
        let close_status = self
            .call(b, natives.closedir, &[directory.into()], "close_status")?
            .into_int_value();
        let close_failed = block("close_failed");
        let pack = block("pack");
        let closed_badly = b.build_int_compare(
            IntPredicate::NE,
            close_status,
            int.const_zero(),
            "closed_badly",
        )?;
        b.build_conditional_branch(closed_badly, close_failed, pack)?;
        b.position_at_end(close_failed);
        let errno = self.errno_value(b)?;
        let status = self.classify(b, errno)?;
        self.free_vector(b, &natives, records)?;
        self.free_vector(b, &natives, offsets)?;
        ret(b, status)?;

        // 目录已关闭，此后失败只释放缓冲。
        let packed_fail = block("packed_fail");
        b.position_at_end(packed_fail);
        self.free_vector(b, &natives, records)?;
        self.free_vector(b, &natives, offsets)?;
        let status = b
            .build_load(int, status_slot, "packed_status")?
            .into_int_value();
        ret(b, status)?;
        let packed_fail_with =
            |b: &Builder<'ctx>, status: IntValue<'ctx>| -> Result<(), LlvmAdapterError> {
                b.build_store(status_slot, status)?;
                b.build_unconditional_branch(packed_fail)?;
                Ok(())
            };
        b.position_at_end(pack);
        let table = b
            .build_load(
                pointer,
                b.build_struct_gep(vector, offsets, 0, "table_slot")?,
                "table",
            )?
            .into_pointer_value();
        let table_length = b
            .build_load(
                size,
                b.build_struct_gep(vector, offsets, 1, "table_length_slot")?,
                "table_length",
            )?
            .into_int_value();
        self.push_dynamic(
            b,
            function,
            &natives,
            records,
            table,
            table_length,
            &packed_fail_with,
        )?;
        let total = b.build_load(int, count, "total")?.into_int_value();
        b.build_store(word, total)?;
        self.push_checked(b, function, &natives, records, word, 4, &packed_fail_with)?;
        let handle = self
            .call(
                b,
                self.malloc,
                &[size.const_int(16, false).into()],
                "handle",
            )?
            .into_pointer_value();
        let no_handle = block("no_handle");
        let store_handle = block("store_handle");
        b.build_conditional_branch(
            b.build_is_null(handle, "handle_failed")?,
            no_handle,
            store_handle,
        )?;
        b.position_at_end(no_handle);
        packed_fail_with(b, self.constant(ALLOCATION_FAILED))?;
        b.position_at_end(store_handle);
        self.free_vector(b, &natives, offsets)?;
        let data = b
            .build_load(
                pointer,
                b.build_struct_gep(vector, records, 0, "data_slot")?,
                "data",
            )?
            .into_pointer_value();
        let length = b
            .build_load(
                size,
                b.build_struct_gep(vector, records, 1, "length_slot")?,
                "length",
            )?
            .into_int_value();
        b.build_store(handle, length)?;
        b.build_store(self.data_slot(b, handle)?, data)?;
        let address = b.build_ptr_to_int(handle, long, "handle_address")?;
        b.build_return(Some(&address))?;

        b.position_at_end(out_of_memory);
        ret(b, self.constant(ALLOCATION_FAILED))?;
        Ok(function)
    }

    /// 追加固定长度的栈上字节；非零状态经 `fail_with` 离开，之后继续在新块中生成。
    #[allow(clippy::too_many_arguments)]
    fn push_checked(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        natives: &DirectoryNatives<'ctx>,
        vector: PointerValue<'ctx>,
        source: PointerValue<'ctx>,
        length: u64,
        fail_with: &dyn Fn(&Builder<'ctx>, IntValue<'ctx>) -> Result<(), LlvmAdapterError>,
    ) -> Result<(), LlvmAdapterError> {
        let length = self.size.const_int(length, false);
        self.push_dynamic(b, function, natives, vector, source, length, fail_with)
    }

    /// 追加 `length` 字节；非零状态经 `fail_with` 离开，之后继续在新块中生成。
    #[allow(clippy::too_many_arguments)]
    fn push_dynamic(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        natives: &DirectoryNatives<'ctx>,
        vector: PointerValue<'ctx>,
        source: PointerValue<'ctx>,
        length: IntValue<'ctx>,
        fail_with: &dyn Fn(&Builder<'ctx>, IntValue<'ctx>) -> Result<(), LlvmAdapterError>,
    ) -> Result<(), LlvmAdapterError> {
        let status = self
            .call(
                b,
                natives.push,
                &[vector.into(), source.into(), length.into()],
                "push_status",
            )?
            .into_int_value();
        let failed = self.context.append_basic_block(function, "push_failed");
        let pushed = self.context.append_basic_block(function, "pushed");
        let error = b.build_int_compare(
            IntPredicate::NE,
            status,
            self.int.const_zero(),
            "push_error",
        )?;
        b.build_conditional_branch(error, failed, pushed)?;
        b.position_at_end(failed);
        fail_with(b, status)?;
        b.position_at_end(pushed);
        Ok(())
    }

    /// 释放缓冲数据（`free(NULL)` 合法）。
    fn free_vector(
        &self,
        b: &Builder<'ctx>,
        natives: &DirectoryNatives<'ctx>,
        vector: PointerValue<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let slot = b.build_struct_gep(natives.vector, vector, 0, "vector_data_slot")?;
        let data = b.build_load(self.pointer, slot, "vector_data")?;
        self.call_void(b, self.free, &[data.into()])
    }

    /// `i32 koven.directory.push(ptr vector, ptr source, i64 length)`：按需倍增后追加字节。
    /// 返回 0；结果超过 Int 上限字节为 -9；realloc 失败为 -6（原数据仍归缓冲所有）。
    fn define_directory_push(
        &self,
        llvm: &LlvmModule<'ctx>,
        vector_type: StructType<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, size, pointer) = (self.int, self.size, self.pointer);
        let function = self.function(
            llvm,
            "koven.directory.push",
            int.fn_type(&[pointer.into(), pointer.into(), size.into()], false),
        );
        let vector = function
            .get_nth_param(0)
            .expect("vector")
            .into_pointer_value();
        let source = function
            .get_nth_param(1)
            .expect("source")
            .into_pointer_value();
        let length = function.get_nth_param(2).expect("length").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let too_large = block("too_large");
        let check_capacity = block("check_capacity");
        let grow = block("grow");
        let grow_failed = block("grow_failed");
        let grown = block("grown");
        let copy = block("copy");
        b.position_at_end(entry);
        let data_slot = b.build_struct_gep(vector_type, vector, 0, "data_slot")?;
        let length_slot = b.build_struct_gep(vector_type, vector, 1, "length_slot")?;
        let capacity_slot = b.build_struct_gep(vector_type, vector, 2, "capacity_slot")?;
        let data = b
            .build_load(pointer, data_slot, "data")?
            .into_pointer_value();
        let filled = b.build_load(size, length_slot, "filled")?.into_int_value();
        let capacity = b
            .build_load(size, capacity_slot, "capacity")?
            .into_int_value();
        // 零长度追加不触碰缓冲：空目录时 data 仍为空指针，不依赖宿主容忍 memcpy(NULL, _, 0)。
        let nonempty = block("nonempty");
        let nothing = block("nothing");
        let zero = b.build_int_compare(IntPredicate::EQ, length, size.const_zero(), "zero")?;
        b.build_conditional_branch(zero, nothing, nonempty)?;
        b.position_at_end(nothing);
        b.build_return(Some(&int.const_zero()))?;
        b.position_at_end(nonempty);
        let wanted = b.build_int_add(filled, length, "wanted")?;
        let over = b.build_int_compare(
            IntPredicate::UGT,
            wanted,
            size.const_int(i32::MAX as u64, false),
            "over",
        )?;
        b.build_conditional_branch(over, too_large, check_capacity)?;
        b.position_at_end(too_large);
        b.build_return(Some(&self.constant(LISTING_TOO_LARGE)))?;

        b.position_at_end(check_capacity);
        let fits = b.build_int_compare(IntPredicate::ULE, wanted, capacity, "fits")?;
        b.build_conditional_branch(fits, copy, grow)?;

        b.position_at_end(grow);
        let empty = b.build_int_compare(IntPredicate::EQ, capacity, size.const_zero(), "empty")?;
        let doubled = b
            .build_select(
                empty,
                size.const_int(DIRECTORY_INITIAL_CAPACITY, false),
                b.build_int_mul(capacity, size.const_int(2, false), "doubled")?,
                "doubled_or_initial",
            )?
            .into_int_value();
        let enough = b.build_int_compare(IntPredicate::UGE, doubled, wanted, "enough")?;
        let next_capacity = b
            .build_select(enough, doubled, wanted, "next_capacity")?
            .into_int_value();
        let resized = self
            .call(
                b,
                self.realloc,
                &[data.into(), next_capacity.into()],
                "resized",
            )?
            .into_pointer_value();
        b.build_conditional_branch(b.build_is_null(resized, "resize_null")?, grow_failed, grown)?;
        b.position_at_end(grow_failed);
        b.build_return(Some(&self.constant(ALLOCATION_FAILED)))?;
        b.position_at_end(grown);
        b.build_store(data_slot, resized)?;
        b.build_store(capacity_slot, next_capacity)?;
        b.build_unconditional_branch(copy)?;

        b.position_at_end(copy);
        let target = b.build_phi(pointer, "target")?;
        target.add_incoming(&[(&data, check_capacity), (&resized, grown)]);
        let target = target.as_basic_value().into_pointer_value();
        // SAFETY: wanted <= capacity, so [filled, wanted) lies inside the allocation.
        let tail =
            unsafe { b.build_in_bounds_gep(self.context.i8_type(), target, &[filled], "tail")? };
        self.call(
            b,
            self.memcpy,
            &[tail.into(), source.into(), length.into()],
            "copy_bytes",
        )?;
        b.build_store(length_slot, wanted)?;
        b.build_return(Some(&int.const_zero()))?;
        Ok(function)
    }
}

#[cfg(test)]
#[path = "directory_tests.rs"]
mod tests;
