//! SPEC-1593：`koven.io.FileSink` 的宿主 helper（Guide 13 文件输出流）。
//!
//! - `i64 koven.file.sink_open(ptr path, i64 path_length, i32 append)`：以
//!   `O_WRONLY｜O_CREAT｜O_CLOEXEC` 加 `O_APPEND`（`append` 非零）或 `O_TRUNC` 打开，新文件 0666
//!   受 umask 约束；阻塞打开（FIFO 等到读者），EINTR 重试。成功返回非负描述符，失败返回负分类码
//!   且不留下描述符；路径复制分配失败返回 [`ALLOCATION_FAILED`]。
//! - `i32 koven.file.sink_write(i64 fd, ptr data, i64 length)`：复用描述符 write-all helper，
//!   空输入不调用宿主；返回 0 或负分类码，不关闭描述符。
//! - `i32 koven.file.close(i64 fd)`：恰好一次宿主 close，不对 EINTR 重试（描述符数字可能已被
//!   复用）；返回 0 或负分类码。`FileHandle` 的 drop glue 调用它并丢弃结果。

use super::*;

impl<'ctx> Natives<'ctx> {
    pub(super) fn define_sink_open(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let function = self.function(
            llvm,
            "koven.file.sink_open",
            long.fn_type(&[pointer.into(), size.into(), int.into()], false),
        );
        let path = function
            .get_nth_param(0)
            .expect("path")
            .into_pointer_value();
        let path_length = function
            .get_nth_param(1)
            .expect("path length")
            .into_int_value();
        let append = function.get_nth_param(2).expect("append").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let out_of_memory = block("out_of_memory");
        let appending = block("appending");
        let truncating = block("truncating");
        b.position_at_end(entry);
        let ret = |b: &Builder<'ctx>, status: IntValue<'ctx>| -> Result<(), LlvmAdapterError> {
            let wide = b.build_int_s_extend(status, long, "status_long")?;
            b.build_return(Some(&wide))?;
            Ok(())
        };
        let c_path = self.c_path(b, function, path, path_length, out_of_memory)?;
        let selected = b.build_int_compare(IntPredicate::NE, append, int.const_zero(), "append")?;
        b.build_conditional_branch(selected, appending, truncating)?;
        for (start, flags) in [
            (appending, libc::O_WRONLY | libc::O_CREAT | libc::O_APPEND),
            (truncating, libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC),
        ] {
            b.position_at_end(start);
            let descriptor = self.open_path(b, function, c_path, flags, &ret)?;
            ret(b, descriptor)?;
        }
        b.position_at_end(out_of_memory);
        ret(b, self.constant(ALLOCATION_FAILED))?;
        Ok(function)
    }

    pub(super) fn define_sink_write(
        &self,
        llvm: &LlvmModule<'ctx>,
        descriptor_write: FunctionValue<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, pointer) = (self.int, self.long, self.pointer);
        let function = self.function(
            llvm,
            "koven.file.sink_write",
            int.fn_type(&[long.into(), pointer.into(), long.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let bytes = function
            .get_nth_param(1)
            .expect("bytes")
            .into_pointer_value();
        let length = function.get_nth_param(2).expect("length").into_int_value();
        let b = &self.context.create_builder();
        b.position_at_end(self.context.append_basic_block(function, "entry"));
        let descriptor = b.build_int_truncate(descriptor, int, "fd")?;
        let length = b.build_int_z_extend_or_bit_cast(length, self.size, "length")?;
        let status = self.write_all_status(b, descriptor_write, descriptor, bytes, length)?;
        b.build_return(Some(&status))?;
        Ok(function)
    }

    /// STD-B2：`i32 koven.file.sink_sync(i64 fd)`：对已打开写描述符调用 `fsync`，EINTR 重试；
    /// 返回 0 或负分类码，不关闭描述符。
    pub(super) fn define_sink_sync(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let fsync = declare(llvm, "fsync", int.fn_type(&[int.into()], false))?;
        let function = self.function(
            llvm,
            "koven.file.sink_sync",
            int.fn_type(&[long.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let attempt = block("fsync_attempt");
        let check = block("fsync_errno");
        let failed = block("fsync_failed");
        let done = block("fsync_done");
        b.position_at_end(entry);
        let descriptor = b.build_int_truncate(descriptor, int, "fd")?;
        b.build_unconditional_branch(attempt)?;
        b.position_at_end(attempt);
        let synced = self
            .call(b, fsync, &[descriptor.into()], "synced")?
            .into_int_value();
        let error = b.build_int_compare(IntPredicate::NE, synced, self.constant(0), "error")?;
        b.build_conditional_branch(error, check, done)?;
        b.position_at_end(check);
        let errno = self.errno_value(b)?;
        let interrupted =
            b.build_int_compare(IntPredicate::EQ, errno, self.constant(libc::EINTR), "eintr")?;
        b.build_conditional_branch(interrupted, attempt, failed)?;
        b.position_at_end(failed);
        let status = self.classify(b, errno)?;
        b.build_return(Some(&status))?;
        b.position_at_end(done);
        b.build_return(Some(&self.constant(0)))?;
        Ok(function)
    }

    pub(super) fn define_close(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let function = self.function(llvm, "koven.file.close", int.fn_type(&[long.into()], false));
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let failed = block("failed");
        let done = block("done");
        b.position_at_end(entry);
        let descriptor = b.build_int_truncate(descriptor, int, "fd")?;
        let closed = self
            .call(b, self.close, &[descriptor.into()], "closed")?
            .into_int_value();
        let error = b.build_int_compare(IntPredicate::NE, closed, self.constant(0), "error")?;
        b.build_conditional_branch(error, failed, done)?;
        b.position_at_end(failed);
        let status = self.classify(b, self.errno_value(b)?)?;
        b.build_return(Some(&status))?;
        b.position_at_end(done);
        b.build_return(Some(&self.constant(0)))?;
        Ok(function)
    }
}
