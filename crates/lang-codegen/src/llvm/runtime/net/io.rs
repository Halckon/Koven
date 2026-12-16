//! NET1 第 2 步：`TcpStream` 的读写 helper（Guide v0.87 网络 owner，SPEC-0971）。
//!
//! - `i64 koven.net.read(i64 fd, ptr data, i64 length)`：length 为 0 时不调用宿主、返回 0；
//!   否则一次 recv，只在 EINTR 时重试。成功返回 0..=length（0 即 EOF），失败返回负状态码；
//!   失败时宿主未写入数组。宿主回报超过请求长度的计数视为 Other（不信任越界进度）。
//! - `i64 koven.net.write(i64 fd, ptr data, i64 length, i32 offset)`：发送 `data[offset..length]`。
//!   offset 越界返回 InvalidInput；后缀为空不调用宿主、返回 0。一次 send，只在 EINTR 时重试；
//!   Linux 带 `MSG_NOSIGNAL`（macOS 已在描述符上设 `SO_NOSIGPIPE`）。宿主报告零进度或超过后缀长度的
//!   进度时返回 Other。
//! - `i32 koven.net.shutdown_write(i64 fd)`：一次 `shutdown(fd, SHUT_WR)`，成功 0，失败负状态码。

use super::*;

impl<'ctx> Natives<'ctx> {
    /// 返回负 i32 状态码（符号扩展为 i64）。
    pub(super) fn return_status(
        &self,
        b: &Builder<'ctx>,
        status: IntValue<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        b.build_return(Some(&b.build_int_s_extend(status, self.long, "status")?))?;
        Ok(())
    }

    /// 宿主调用返回负值后：EINTR 跳回 `retry`，否则返回分类后的状态码。
    pub(super) fn retry_on_interrupt(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        retry: inkwell::basic_block::BasicBlock<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        self.retry_on_interrupt_with(b, function, retry, &[])
    }

    /// 同 `retry_on_interrupt`，非 EINTR 的 errno 按 `status_from_errno_with(overrides)` 分类。
    pub(super) fn retry_on_interrupt_with(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        retry: inkwell::basic_block::BasicBlock<'ctx>,
        overrides: &[(i32, i32)],
    ) -> Result<(), LlvmAdapterError> {
        let give_up = self.context.append_basic_block(function, "give_up");
        let errno = self.errno_value(b)?;
        let interrupted = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::EINTR),
            "interrupted",
        )?;
        b.build_conditional_branch(interrupted, retry, give_up)?;
        b.position_at_end(give_up);
        let status = self.status_from_errno_with(b, overrides)?;
        self.return_status(b, status)
    }

    /// `i64 koven.net.read(i64 fd, ptr data, i64 length)`。
    pub(super) fn define_read(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let pointer = self.context.ptr_type(AddressSpace::default());
        let function = self.function(
            llvm,
            "koven.net.read",
            long.fn_type(&[long.into(), pointer.into(), long.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let data = function
            .get_nth_param(1)
            .expect("data")
            .into_pointer_value();
        let length = function.get_nth_param(2).expect("length").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let empty = block("empty");
        let attempt = block("attempt");
        let refused = block("recv_failed");
        let received = block("received");
        let overrun = block("overrun");
        let accepted = block("accepted");

        b.position_at_end(entry);
        let fd = b.build_int_truncate(descriptor, int, "fd")?;
        let nothing = b.build_int_compare(
            IntPredicate::SLE,
            length,
            long.const_zero(),
            "nothing_to_read",
        )?;
        b.build_conditional_branch(nothing, empty, attempt)?;

        b.position_at_end(empty);
        b.build_return(Some(&long.const_zero()))?;

        b.position_at_end(attempt);
        let count = self.call(
            b,
            self.recv,
            &[
                fd.into(),
                data.into(),
                length.into(),
                self.constant(0).into(),
            ],
            "count",
        )?;
        let error =
            b.build_int_compare(IntPredicate::SLT, count, long.const_zero(), "recv_error")?;
        b.build_conditional_branch(error, refused, received)?;

        b.position_at_end(refused);
        self.retry_on_interrupt(b, function, attempt)?;

        b.position_at_end(received);
        let beyond = b.build_int_compare(IntPredicate::SGT, count, length, "beyond_request")?;
        b.build_conditional_branch(beyond, overrun, accepted)?;

        b.position_at_end(overrun);
        self.return_status(b, self.constant(OTHER))?;

        b.position_at_end(accepted);
        b.build_return(Some(&count))?;
        Ok(function)
    }

    /// `i64 koven.net.write(i64 fd, ptr data, i64 length, i32 offset)`。
    pub(super) fn define_write(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let pointer = self.context.ptr_type(AddressSpace::default());
        let function = self.function(
            llvm,
            "koven.net.write",
            long.fn_type(
                &[long.into(), pointer.into(), long.into(), int.into()],
                false,
            ),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let data = function
            .get_nth_param(1)
            .expect("data")
            .into_pointer_value();
        let length = function.get_nth_param(2).expect("length").into_int_value();
        let offset = function.get_nth_param(3).expect("offset").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let invalid = block("invalid_offset");
        let in_range = block("in_range");
        let empty = block("empty");
        let attempt = block("attempt");
        let refused = block("send_failed");
        let returned = block("returned");
        let stalled = block("stalled");
        let sent = block("sent");

        b.position_at_end(entry);
        let fd = b.build_int_truncate(descriptor, int, "fd")?;
        let start = b.build_int_s_extend(offset, long, "start")?;
        let below =
            b.build_int_compare(IntPredicate::SLT, start, long.const_zero(), "offset_below")?;
        let above = b.build_int_compare(IntPredicate::SGT, start, length, "offset_above")?;
        let out_of_range = b.build_or(below, above, "offset_invalid")?;
        b.build_conditional_branch(out_of_range, invalid, in_range)?;

        b.position_at_end(invalid);
        self.return_status(b, self.constant(INVALID_INPUT))?;

        b.position_at_end(in_range);
        let remaining = b.build_int_sub(length, start, "remaining")?;
        let nothing = b.build_int_compare(
            IntPredicate::EQ,
            remaining,
            long.const_zero(),
            "nothing_to_send",
        )?;
        let suffix =
            unsafe { b.build_in_bounds_gep(self.context.i8_type(), data, &[start], "suffix")? };
        b.build_conditional_branch(nothing, empty, attempt)?;

        b.position_at_end(empty);
        b.build_return(Some(&long.const_zero()))?;

        b.position_at_end(attempt);
        #[cfg(target_os = "linux")]
        let flags = libc::MSG_NOSIGNAL;
        #[cfg(target_os = "macos")]
        let flags = 0;
        let count = self.call(
            b,
            self.send,
            &[
                fd.into(),
                suffix.into(),
                remaining.into(),
                self.constant(flags).into(),
            ],
            "count",
        )?;
        let error =
            b.build_int_compare(IntPredicate::SLT, count, long.const_zero(), "send_error")?;
        b.build_conditional_branch(error, refused, returned)?;

        b.position_at_end(refused);
        self.retry_on_interrupt(b, function, attempt)?;

        b.position_at_end(returned);
        let zero =
            b.build_int_compare(IntPredicate::EQ, count, long.const_zero(), "no_progress")?;
        let beyond = b.build_int_compare(IntPredicate::SGT, count, remaining, "beyond_suffix")?;
        let untrusted = b.build_or(zero, beyond, "untrusted_progress")?;
        b.build_conditional_branch(untrusted, stalled, sent)?;

        b.position_at_end(stalled);
        self.return_status(b, self.constant(OTHER))?;

        b.position_at_end(sent);
        b.build_return(Some(&count))?;
        Ok(function)
    }

    /// `i32 koven.net.shutdown_write(i64 fd)`。
    pub(super) fn define_shutdown_write(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let function = self.function(
            llvm,
            "koven.net.shutdown_write",
            int.fn_type(&[long.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let failed = block("failed");
        let done = block("done");

        b.position_at_end(entry);
        let fd = b.build_int_truncate(descriptor, int, "fd")?;
        let result = self.call(
            b,
            self.shutdown,
            &[fd.into(), self.constant(libc::SHUT_WR).into()],
            "shutdown",
        )?;
        let error = b.build_int_compare(
            IntPredicate::SLT,
            result,
            self.constant(0),
            "shutdown_error",
        )?;
        b.build_conditional_branch(error, failed, done)?;

        b.position_at_end(failed);
        let status = self.status_from_errno(b)?;
        b.build_return(Some(&status))?;

        b.position_at_end(done);
        b.build_return(Some(&self.constant(0)))?;
        Ok(function)
    }
}
