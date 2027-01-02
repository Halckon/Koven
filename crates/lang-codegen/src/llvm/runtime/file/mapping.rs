//! STD-MAP：只读 `FileMapping` 的宿主 helper。
//!
//! 安全性边界：
//! - 只接受普通文件（目录返回 `-11`，非普通文件返回 `-10`，负文件大小返回 `-8`）。
//! - 不调用 `mmap`：打开成功返回描述符，由 Koven 侧 `fileAdopt` 收为唯一释放凭据，析构或
//!   显式 close 至多关闭一次；地址与控制块都不交给 Koven 代码，伪造的值无法触达宿主内存。
//! - 切片读取以 `pread` 读满请求字节，不移动偏移；文件在打开后变短时返回 `-7`，不会产生 `SIGBUS`。
use super::directory::STAT_SIZE;
use super::*;

const INVALID_INPUT: i32 = -10;
const IS_DIRECTORY: i32 = -11;
const NEGATIVE_SIZE: i32 = -8;
/// 打开后文件变短、切片尚未读满即到 EOF（与 `read_chunk` 的 EOF 码相同）。
const END_OF_INPUT: i32 = -7;

impl<'ctx> Natives<'ctx> {
    pub(super) fn define_mapping_open(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (long, size, pointer) = (self.long, self.size, self.pointer);
        let fstat = self.declare_fstat(llvm)?;
        let function = self.function(
            llvm,
            "koven.file.mapping_open",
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
        let stat_failed = block("stat_failed");
        let examined = block("examined");
        let is_dir = block("is_dir");
        let check_reg = block("check_reg");
        let not_reg = block("not_reg");
        let check_size = block("check_size");
        let bad_size = block("bad_size");
        let opened = block("opened");

        b.position_at_end(entry);
        let stat_buffer =
            b.build_alloca(long.array_type(STAT_SIZE.div_ceil(8) as u32), "stat_buffer")?;
        let ret = |b: &Builder<'ctx>, status: IntValue<'ctx>| self.return_status(b, status);
        let c_path = self.c_path(b, function, path, path_length, out_of_memory)?;
        // 使用 O_NONBLOCK 避免无写端 FIFO 在 open 阶段永久阻塞；随后仍由同句柄 fstat 拒绝非普通文件。
        let descriptor =
            self.open_path(b, function, c_path, libc::O_RDONLY | libc::O_NONBLOCK, &ret)?;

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
        let dir_cond = b.build_int_compare(
            IntPredicate::EQ,
            format,
            format.get_type().const_int(libc::S_IFDIR as u64, false),
            "is_directory",
        )?;
        b.build_conditional_branch(dir_cond, is_dir, check_reg)?;

        b.position_at_end(is_dir);
        self.call(b, self.close, &[descriptor.into()], "close_dir")?;
        ret(b, self.constant(IS_DIRECTORY))?;

        b.position_at_end(check_reg);
        let reg_cond = b.build_int_compare(
            IntPredicate::EQ,
            format,
            format.get_type().const_int(libc::S_IFREG as u64, false),
            "is_regular",
        )?;
        b.build_conditional_branch(reg_cond, check_size, not_reg)?;

        b.position_at_end(not_reg);
        self.call(b, self.close, &[descriptor.into()], "close_non_reg")?;
        ret(b, self.constant(INVALID_INPUT))?;

        b.position_at_end(check_size);
        let file_size = self.stat_file_size(b, stat_buffer)?;
        let neg_cond =
            b.build_int_compare(IntPredicate::SLT, file_size, long.const_zero(), "neg_size")?;
        b.build_conditional_branch(neg_cond, bad_size, opened)?;

        b.position_at_end(bad_size);
        self.call(b, self.close, &[descriptor.into()], "close_bad_size")?;
        ret(b, self.constant(NEGATIVE_SIZE))?;

        b.position_at_end(opened);
        let wide = b.build_int_z_extend(descriptor, long, "descriptor_long")?;
        b.build_return(Some(&wide))?;

        b.position_at_end(out_of_memory);
        ret(b, self.constant(ALLOCATION_FAILED))?;
        Ok(function)
    }

    /// `i64 koven.file.mapping_read_slice(i64 fd, i64 offset, i32 count)`：以 `pread` 读满 `count`
    /// 字节（`count > 0`，由 Koven 侧保证范围在打开时长度之内），EINTR 重试；读到 EOF 仍未满返回
    /// `-7`，其他失败返回分类码，成功返回与 `read_chunk` 同布局的缓冲句柄。
    pub(super) fn define_mapping_read_slice(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let i8 = self.context.i8_type();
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
            "koven.file.mapping_read_slice",
            long.fn_type(&[long.into(), long.into(), int.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let offset = function.get_nth_param(1).expect("offset").into_int_value();
        let count = function.get_nth_param(2).expect("count").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let invalid = block("invalid");
        let allocate = block("allocate");
        let no_buffer = block("no_buffer");
        let attempt = block("pread_attempt");
        let got = block("pread_some");
        let no_progress = block("pread_no_progress");
        let read_errno = block("pread_errno");
        let read_failed = block("pread_failed");
        let shrunk = block("shrunk");
        let filled = block("filled");

        b.position_at_end(entry);
        let done_slot = b.build_alloca(size, "done_slot")?;
        let descriptor = b.build_int_truncate(descriptor, int, "fd")?;
        let positive =
            b.build_int_compare(IntPredicate::SGT, count, int.const_zero(), "positive")?;
        let in_range =
            b.build_int_compare(IntPredicate::SGE, offset, long.const_zero(), "in_range")?;
        let valid = b.build_and(positive, in_range, "valid")?;
        b.build_conditional_branch(valid, allocate, invalid)?;

        b.position_at_end(invalid);
        self.return_status(b, self.constant(INVALID_INPUT))?;

        b.position_at_end(allocate);
        let total = b.build_int_z_extend(count, size, "total")?;
        let buffer = self
            .call(b, self.malloc, &[total.into()], "buffer")?
            .into_pointer_value();
        b.build_store(done_slot, size.const_zero())?;
        b.build_conditional_branch(
            b.build_is_null(buffer, "buffer_failed")?,
            no_buffer,
            attempt,
        )?;

        b.position_at_end(no_buffer);
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;

        b.position_at_end(attempt);
        let done = b.build_load(size, done_slot, "done")?.into_int_value();
        // SAFETY: done < total, and buffer holds total bytes.
        let target = unsafe { b.build_in_bounds_gep(i8, buffer, &[done], "target")? };
        let remaining = b.build_int_sub(total, done, "remaining")?;
        let done_long = b.build_int_z_extend_or_bit_cast(done, long, "done_long")?;
        let position = b.build_int_add(offset, done_long, "position")?;
        let read = self
            .call(
                b,
                pread,
                &[
                    descriptor.into(),
                    target.into(),
                    remaining.into(),
                    position.into(),
                ],
                "read",
            )?
            .into_int_value();
        let progressed =
            b.build_int_compare(IntPredicate::SGT, read, size.const_zero(), "progressed")?;
        b.build_conditional_branch(progressed, got, no_progress)?;

        b.position_at_end(got);
        let next = b.build_int_add(done, read, "next")?;
        b.build_store(done_slot, next)?;
        let complete = b.build_int_compare(IntPredicate::EQ, next, total, "complete")?;
        b.build_conditional_branch(complete, filled, attempt)?;

        b.position_at_end(no_progress);
        let failed = b.build_int_compare(IntPredicate::SLT, read, size.const_zero(), "failed")?;
        b.build_conditional_branch(failed, read_errno, shrunk)?;

        b.position_at_end(read_errno);
        let errno = self.errno_value(b)?;
        let interrupted =
            b.build_int_compare(IntPredicate::EQ, errno, self.constant(libc::EINTR), "eintr")?;
        b.build_conditional_branch(interrupted, attempt, read_failed)?;

        b.position_at_end(read_failed);
        let status = self.classify(b, errno)?;
        self.call_void(b, self.free, &[buffer.into()])?;
        self.return_status(b, status)?;

        b.position_at_end(shrunk);
        self.call_void(b, self.free, &[buffer.into()])?;
        self.return_status(b, self.constant(END_OF_INPUT))?;

        b.position_at_end(filled);
        self.return_buffer_handle(b, function, buffer, total)?;
        Ok(function)
    }
}
