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
//! - SPEC-1031（NET3）`i64 koven.net.read_range(i64 fd, ptr data, i64 length, i32 start, i32 end)` 与
//!   `i64 koven.net.write_range(...)`：先检查 `0 ≤ start ≤ end ≤ length`（越界返回 InvalidInput，不调用
//!   宿主、不触碰数组；`net.ko` 已先检查一次，这里是纵深防御），再对 `data[start, end)` 执行与
//!   `read`／`write` 相同的规则（空区间返回 0、不调用宿主）。区间外的元素不读不写。
//! - SPEC-1034 `i64 koven.net.read_timed(i64 fd, ptr data, i64 length, i32 start, i32 end, i64 deadline)`
//!   与 `koven.net.write_timed(...)`：区间检查与空区间规则先于时限；之后进入等待循环（POLLIN／POLLOUT），
//!   截止时间已过时不调用 `poll`／`recv`／`send`，直接返回 -11。就绪后一次带 `MSG_DONTWAIT` 的
//!   recv／send（流描述符本身保持阻塞，无时限路径不变）；EAGAIN 与 EINTR 回到循环头按剩余时间继续。
//!   XNU 的 send 不理会 `MSG_DONTWAIT`，所以带时限的写在那一次 send 前后用 `fcntl` 临时打开
//!   `O_NONBLOCK`，每条路径都恢复原标志（两宿主同一路径）。
//!   读到期时数组不变；写一旦有进度即返回该计数（短写），到期且无进度返回 -11。

use inkwell::types::BasicMetadataTypeEnum;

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

    /// NET3：在当前块检查半开区间 `0 ≤ start ≤ end ≤ length`（`start`/`end` 为 i32，`length` 为 i64）；
    /// 越界时返回 InvalidInput，不调用宿主、不触碰数组。返回符号扩展后的 `(start, end)`，builder 位于
    /// 通过检查的块。
    pub(super) fn check_range(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        length: IntValue<'ctx>,
        start: IntValue<'ctx>,
        end: IntValue<'ctx>,
    ) -> Result<(IntValue<'ctx>, IntValue<'ctx>), LlvmAdapterError> {
        let long = self.long;
        let invalid = self.context.append_basic_block(function, "invalid_range");
        let in_range = self.context.append_basic_block(function, "in_range");
        let start = b.build_int_s_extend(start, long, "range_start")?;
        let end = b.build_int_s_extend(end, long, "range_end")?;
        let below =
            b.build_int_compare(IntPredicate::SLT, start, long.const_zero(), "start_below")?;
        let crossed = b.build_int_compare(IntPredicate::SGT, start, end, "start_after_end")?;
        let beyond = b.build_int_compare(IntPredicate::SGT, end, length, "end_beyond")?;
        let bad = b.build_or(below, crossed, "range_bad")?;
        let bad = b.build_or(bad, beyond, "range_invalid")?;
        b.build_conditional_branch(bad, invalid, in_range)?;
        b.position_at_end(invalid);
        self.return_status(b, self.constant(INVALID_INPUT))?;
        b.position_at_end(in_range);
        Ok((start, end))
    }

    /// `i64 koven.net.read(i64 fd, ptr data, i64 length)`，或 NET3 的
    /// `i64 koven.net.read_range(i64 fd, ptr data, i64 length, i32 start, i32 end)`：先检查区间，
    /// 再对 `data[start, end)` 做与 `read` 相同的一次 recv。
    pub(super) fn define_read(
        &self,
        llvm: &LlvmModule<'ctx>,
        ranged: bool,
        timed: bool,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        debug_assert!(ranged || !timed, "timed reads are ranged");
        let (int, long) = (self.int, self.long);
        let pointer = self.context.ptr_type(AddressSpace::default());
        let mut parameters: Vec<BasicMetadataTypeEnum<'ctx>> =
            vec![long.into(), pointer.into(), long.into()];
        if ranged {
            parameters.push(int.into());
            parameters.push(int.into());
        }
        if timed {
            parameters.push(long.into());
        }
        let function = self.function(
            llvm,
            match (ranged, timed) {
                (_, true) => "koven.net.read_timed",
                (true, false) => "koven.net.read_range",
                (false, false) => "koven.net.read",
            },
            long.fn_type(&parameters, false),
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
        // 区间形态把请求收窄到 `data[start, end)`；非区间形态即整个数组。
        let (base, length) = if ranged {
            let start = function.get_nth_param(3).expect("start").into_int_value();
            let end = function.get_nth_param(4).expect("end").into_int_value();
            let (start, end) = self.check_range(b, function, length, start, end)?;
            // SAFETY: check_range proved 0 <= start <= end <= length, so the offset stays inside
            // (or one past) the caller array.
            let base = unsafe { b.build_in_bounds_gep(self.byte, data, &[start], "range_base")? };
            (base, b.build_int_sub(end, start, "range_length")?)
        } else {
            (data, length)
        };
        let nothing = b.build_int_compare(
            IntPredicate::SLE,
            length,
            long.const_zero(),
            "nothing_to_read",
        )?;
        b.build_conditional_branch(nothing, empty, attempt)?;

        b.position_at_end(empty);
        b.build_return(Some(&long.const_zero()))?;

        // SPEC-1034：带时限形态先等可读，再做一次不阻塞的 recv；EAGAIN／EINTR 回到等待。
        let (call_block, retry) =
            self.timed_prelude(b, function, attempt, fd, libc::POLLIN, timed.then_some(5))?;
        b.position_at_end(call_block);
        let flags = if timed { libc::MSG_DONTWAIT } else { 0 };
        let count = self.call(
            b,
            self.recv,
            &[
                fd.into(),
                base.into(),
                length.into(),
                self.constant(flags).into(),
            ],
            "count",
        )?;
        let error =
            b.build_int_compare(IntPredicate::SLT, count, long.const_zero(), "recv_error")?;
        b.build_conditional_branch(error, refused, received)?;

        b.position_at_end(refused);
        match retry {
            Some(head) => self.retry_on_would_block(b, function, head, &[])?,
            None => self.retry_on_interrupt(b, function, attempt)?,
        }

        b.position_at_end(received);
        let beyond = b.build_int_compare(IntPredicate::SGT, count, length, "beyond_request")?;
        b.build_conditional_branch(beyond, overrun, accepted)?;

        b.position_at_end(overrun);
        self.return_status(b, self.constant(OTHER))?;

        b.position_at_end(accepted);
        b.build_return(Some(&count))?;
        Ok(function)
    }

    /// `i64 koven.net.write(i64 fd, ptr data, i64 length, i32 offset)`，或 NET3 的
    /// `i64 koven.net.write_range(i64 fd, ptr data, i64 length, i32 start, i32 end)`：前者发送
    /// `data[offset..length]`，后者发送 `data[start, end)`；其余同一次 send 的规则。
    pub(super) fn define_write(
        &self,
        llvm: &LlvmModule<'ctx>,
        ranged: bool,
        timed: bool,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        debug_assert!(ranged || !timed, "timed writes are ranged");
        let (int, long) = (self.int, self.long);
        let pointer = self.context.ptr_type(AddressSpace::default());
        let mut parameters: Vec<BasicMetadataTypeEnum<'ctx>> =
            vec![long.into(), pointer.into(), long.into(), int.into()];
        if ranged {
            parameters.push(int.into());
        }
        if timed {
            parameters.push(long.into());
        }
        let function = self.function(
            llvm,
            match (ranged, timed) {
                (_, true) => "koven.net.write_timed",
                (true, false) => "koven.net.write_range",
                (false, false) => "koven.net.write",
            },
            long.fn_type(&parameters, false),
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
        let empty = block("empty");
        let attempt = block("attempt");
        let refused = block("send_failed");
        let returned = block("returned");
        let stalled = block("stalled");
        let sent = block("sent");

        b.position_at_end(entry);
        let fd = b.build_int_truncate(descriptor, int, "fd")?;
        let (start, limit) = if ranged {
            let end = function.get_nth_param(4).expect("end").into_int_value();
            self.check_range(b, function, length, offset, end)?
        } else {
            let invalid = block("invalid_offset");
            let in_range = block("in_range");
            let start = b.build_int_s_extend(offset, long, "start")?;
            let below =
                b.build_int_compare(IntPredicate::SLT, start, long.const_zero(), "offset_below")?;
            let above = b.build_int_compare(IntPredicate::SGT, start, length, "offset_above")?;
            let out_of_range = b.build_or(below, above, "offset_invalid")?;
            b.build_conditional_branch(out_of_range, invalid, in_range)?;
            b.position_at_end(invalid);
            self.return_status(b, self.constant(INVALID_INPUT))?;
            b.position_at_end(in_range);
            (start, length)
        };
        let remaining = b.build_int_sub(limit, start, "remaining")?;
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

        // SPEC-1034：带时限形态先等可写，再做一次不阻塞的 send（可能短写）。
        let (call_block, retry) =
            self.timed_prelude(b, function, attempt, fd, libc::POLLOUT, timed.then_some(5))?;
        b.position_at_end(call_block);
        // SPEC-1034 §3.2：XNU 的 send 不理会 MSG_DONTWAIT（sosend 只看 SS_NBIO／内核私有的 MSG_NBIO），
        // 阻塞流上的大 send 会一直等到全部入队。带时限形态因此在这一次 send 前后临时打开 O_NONBLOCK，
        // 并在成功、EAGAIN 与失败的每条路径上恢复原标志；两宿主同一路径，MSG_DONTWAIT 仍保留。
        let original = match retry {
            Some(_) => {
                let flags_failed = block("flags_failed");
                let original = self.file_flags(b, function, fd, flags_failed)?;
                let nonblocking = b.build_or(
                    original,
                    self.constant(libc::O_NONBLOCK),
                    "send_nonblocking",
                )?;
                self.set_file_flags(b, function, fd, nonblocking, flags_failed)?;
                let resume = b.get_insert_block().expect("send block");
                b.position_at_end(flags_failed);
                let status = self.status_from_errno(b)?;
                self.return_status(b, status)?;
                b.position_at_end(resume);
                Some(original)
            }
            None => None,
        };
        #[cfg(target_os = "linux")]
        let flags = libc::MSG_NOSIGNAL;
        #[cfg(target_os = "macos")]
        let flags = 0;
        let flags = flags | if timed { libc::MSG_DONTWAIT } else { 0 };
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
        match (retry, original) {
            (Some(head), Some(original)) => {
                let restored = block("send_restored");
                b.build_conditional_branch(error, refused, restored)?;
                // 先把 send 的 errno 分类，再恢复标志（fcntl 会改写 errno）。恢复失败时描述符状态
                // 未知，按 fcntl 的 errno 报告失败（只可能是并发关闭造成的 EBADF）。
                b.position_at_end(refused);
                let errno = self.errno_value(b)?;
                let retry = self.would_block(b)?;
                let status = self.status_from_code_with(b, errno, &[])?;
                let restore_failed = block("restore_failed");
                self.set_file_flags(b, function, fd, original, restore_failed)?;
                let give_up = block("give_up");
                b.build_conditional_branch(retry, head, give_up)?;
                b.position_at_end(give_up);
                self.return_status(b, status)?;
                b.position_at_end(restored);
                self.set_file_flags(b, function, fd, original, restore_failed)?;
                b.build_unconditional_branch(returned)?;
                b.position_at_end(restore_failed);
                let status = self.status_from_errno(b)?;
                self.return_status(b, status)?;
            }
            _ => {
                b.build_conditional_branch(error, refused, returned)?;
                b.position_at_end(refused);
                self.retry_on_interrupt(b, function, attempt)?;
            }
        }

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
