//! SPEC-1034（NET3 超时运行时）：单调时钟截止时间与 `poll` 等待循环。
//!
//! 只在 `runtime/net.rs` 及其子模块声明 `poll`、`clock_gettime`、`getsockopt`（`fcntl` 已由
//! [`super::Natives`] 声明）。不用 `SO_RCVTIMEO`／`SO_SNDTIMEO`：时限由本模块按单调时钟自己判定，
//! 不把宿主的粒度、零值与负值约定带进语言（候选稿 §5.1）。
//!
//! - `i64 koven.net.deadline(i64 timeout_ns)`：读 `CLOCK_MONOTONIC`，返回「现在 + timeout」纳秒；
//!   负时长按 0（结果即现在），和超过 `i64::MAX` 时饱和到 `i64::MAX`。成功结果恒非负；时钟读取失败
//!   返回 Other（-6）。
//! - 等待循环（[`Natives::emit_wait`]）：每轮先读时钟，「现在 ≥ 截止时间」即到期（截止时间已过时
//!   一次 `poll` 都不做）；否则把剩余纳秒向上取整为毫秒、截到 `INT_MAX` 后做一次 `poll`。`poll`
//!   返回 0（宿主计时偏早或分段等待）与 EINTR 都回到循环头按剩余时间继续，不重置截止时间、不早返回；
//!   其他失败按 errno 分类。就绪后由调用方做一次不阻塞的系统调用：recv／recvmsg 带 `MSG_DONTWAIT`
//!   （两宿主的接收路径都遵守它）；send 另在调用前后临时打开 `O_NONBLOCK`，因为 XNU 的 `sosend` 只看
//!   `SS_NBIO`，对 `MSG_DONTWAIT` 照样阻塞（SPEC-1034 §3.2）。EAGAIN（虚假就绪）同样回到循环头。
//!   POLLHUP／POLLERR 不单独解释，交给随后的系统调用按现有分类报告。
//!   无截止时间的形态（监听器上的无时限 accept）以 `poll(-1)` 走同一循环。

use inkwell::{basic_block::BasicBlock, types::IntType};

use super::*;

const NANOS_PER_MILLI: u64 = 1_000_000;
const NANOS_PER_SECOND: u64 = 1_000_000_000;
/// 单次 `poll` 的最长等待（毫秒），即 `INT_MAX`；更长的时限由循环分段等待。
pub(super) const POLL_MAX_MILLIS: u64 = i32::MAX as u64;
const TIMESPEC_SIZE: u32 = std::mem::size_of::<libc::timespec>() as u32;
const TV_NSEC_OFFSET: u64 = std::mem::offset_of!(libc::timespec, tv_nsec) as u64;
const POLLFD_SIZE: u32 = std::mem::size_of::<libc::pollfd>() as u32;
const POLLFD_EVENTS_OFFSET: u64 = std::mem::offset_of!(libc::pollfd, events) as u64;
const POLLFD_REVENTS_OFFSET: u64 = std::mem::offset_of!(libc::pollfd, revents) as u64;
// `clockid_t` is `i32` on Linux and `u32` on macOS; both CLOCK_MONOTONIC values fit in i32.
#[cfg(target_os = "macos")]
const CLOCK_MONOTONIC_ID: i32 = libc::CLOCK_MONOTONIC as i32;
#[cfg(not(target_os = "macos"))]
const CLOCK_MONOTONIC_ID: i32 = libc::CLOCK_MONOTONIC;

// 两宿主（Linux x86_64/aarch64、macOS arm64）的 `time_t` 与 `long` 都是 64 位，`pollfd` 为
// `{ int, short, short }`；不满足时拒绝编译，而不是生成错误布局。
const _: () = assert!(std::mem::size_of::<libc::time_t>() == 8);
const _: () = assert!(TIMESPEC_SIZE == 16 && TV_NSEC_OFFSET == 8);
const _: () = assert!(POLLFD_SIZE == 8 && POLLFD_EVENTS_OFFSET == 4 && POLLFD_REVENTS_OFFSET == 6);

/// SPEC-1034 新增的宿主接口。
pub(super) struct Timing<'ctx> {
    poll: FunctionValue<'ctx>,
    clock_gettime: FunctionValue<'ctx>,
    getsockopt: FunctionValue<'ctx>,
}

impl<'ctx> Timing<'ctx> {
    pub(super) fn declare(
        context: &'ctx Context,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<Self, LlvmAdapterError> {
        let int = context.i32_type();
        let pointer = context.ptr_type(AddressSpace::default());
        // `nfds_t`：Linux 为 `unsigned long`，macOS 为 `unsigned int`。
        let nfds: IntType<'ctx> = match std::mem::size_of::<libc::nfds_t>() {
            4 => context.i32_type(),
            _ => context.i64_type(),
        };
        Ok(Self {
            poll: declare(
                llvm,
                "poll",
                int.fn_type(&[pointer.into(), nfds.into(), int.into()], false),
            )?,
            clock_gettime: declare(
                llvm,
                "clock_gettime",
                int.fn_type(&[int.into(), pointer.into()], false),
            )?,
            getsockopt: declare(
                llvm,
                "getsockopt",
                int.fn_type(
                    &[
                        int.into(),
                        int.into(),
                        int.into(),
                        pointer.into(),
                        pointer.into(),
                    ],
                    false,
                ),
            )?,
        })
    }
}

impl<'ctx> Natives<'ctx> {
    /// 读 `CLOCK_MONOTONIC` 并换算为纳秒；失败（errno 已设）跳到 `failed`。返回时 builder 位于成功块。
    pub(super) fn monotonic_now(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        failed: BasicBlock<'ctx>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let long = self.long;
        let spec_type = self.byte.array_type(TIMESPEC_SIZE);
        let spec = entry_alloca(b, spec_type, "timespec")?;
        b.build_store(spec, spec_type.const_zero())?;
        let result = self.call(
            b,
            self.timing.clock_gettime,
            &[self.constant(CLOCK_MONOTONIC_ID).into(), spec.into()],
            "clock",
        )?;
        let ok = self.context.append_basic_block(function, "clock_ok");
        let error =
            b.build_int_compare(IntPredicate::SLT, result, self.constant(0), "clock_error")?;
        b.build_conditional_branch(error, failed, ok)?;
        b.position_at_end(ok);
        let seconds = b.build_load(long, spec, "tv_sec")?.into_int_value();
        let nanos = b
            .build_load(long, self.byte_slot(b, spec, TV_NSEC_OFFSET)?, "tv_nsec")?
            .into_int_value();
        let scaled = b.build_int_mul(
            seconds,
            long.const_int(NANOS_PER_SECOND, false),
            "seconds_ns",
        )?;
        Ok(b.build_int_add(scaled, nanos, "now_ns")?)
    }

    /// `i64 koven.net.deadline(i64 timeout_ns)`。
    pub(super) fn define_deadline(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let long = self.long;
        let function = self.function(
            llvm,
            "koven.net.deadline",
            long.fn_type(&[long.into()], false),
        );
        let timeout = function.get_nth_param(0).expect("timeout").into_int_value();
        let b = &self.context.create_builder();
        let entry = self.context.append_basic_block(function, "entry");
        let failed = self.context.append_basic_block(function, "clock_failed");
        b.position_at_end(entry);
        let now = self.monotonic_now(b, function, failed)?;
        let negative =
            b.build_int_compare(IntPredicate::SLT, timeout, long.const_zero(), "negative")?;
        let timeout = b
            .build_select(negative, long.const_zero(), timeout, "timeout")?
            .into_int_value();
        let room = b.build_int_sub(long.const_int(i64::MAX as u64, false), now, "room")?;
        let saturate = b.build_int_compare(IntPredicate::SGT, timeout, room, "saturate")?;
        let sum = b.build_int_add(now, timeout, "deadline")?;
        let deadline = b.build_select(
            saturate,
            long.const_int(i64::MAX as u64, false),
            sum,
            "saturated",
        )?;
        b.build_return(Some(&deadline))?;
        b.position_at_end(failed);
        b.build_return(Some(&long.const_int(OTHER as u64, true)))?;
        Ok(function)
    }

    /// 生成等待循环并返回循环头；调用方自己跳入循环头，EAGAIN／EINTR 时也跳回它。返回时 builder 位于
    /// `poll` 报告就绪的块。`deadline` 为 `None` 时无限等待。`exits` 为 `(timed_out, failed)`：到期跳到
    /// `timed_out`；时钟或 `poll` 失败（errno 已设）跳到 `failed`，由调用方按 errno 分类（必要时先关闭
    /// 描述符）。
    pub(super) fn emit_wait(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        descriptor: IntValue<'ctx>,
        events: i16,
        deadline: Option<IntValue<'ctx>>,
        exits: (BasicBlock<'ctx>, BasicBlock<'ctx>),
    ) -> Result<BasicBlock<'ctx>, LlvmAdapterError> {
        let (timed_out, failed) = exits;
        let long = self.long;
        let block = |name| self.context.append_basic_block(function, name);
        let head = block("wait");
        let polled = block("polled");
        let poll_failed = block("poll_failed");
        let returned = block("poll_returned");
        let ready = block("wait_ready");
        let pollfd_type = self.byte.array_type(POLLFD_SIZE);
        // entry_alloca 用独立 builder 把 alloca 放进 entry 块，不移动调用方的插入点。
        let pollfd = entry_alloca(b, pollfd_type, "pollfd")?;

        b.position_at_end(head);
        let timeout = match deadline {
            Some(deadline) => {
                let now = self.monotonic_now(b, function, failed)?;
                let expired = b.build_int_compare(IntPredicate::SGE, now, deadline, "expired")?;
                let remaining_block = block("remaining");
                b.build_conditional_branch(expired, timed_out, remaining_block)?;
                b.position_at_end(remaining_block);
                // deadline > now ≥ 0，差值不溢出；向上取整为毫秒（不早返回），截到 INT_MAX。
                let remaining = b.build_int_sub(deadline, now, "remaining_ns")?;
                let milli = long.const_int(NANOS_PER_MILLI, false);
                let whole = b.build_int_signed_div(remaining, milli, "remaining_ms")?;
                let rest = b.build_int_signed_rem(remaining, milli, "remaining_rest")?;
                let partial =
                    b.build_int_compare(IntPredicate::NE, rest, long.const_zero(), "partial_ms")?;
                let partial = b.build_int_z_extend(partial, long, "round_up")?;
                let rounded = b.build_int_add(whole, partial, "rounded_ms")?;
                let cap = long.const_int(POLL_MAX_MILLIS, false);
                let over = b.build_int_compare(IntPredicate::SGT, rounded, cap, "over_cap")?;
                let capped = b
                    .build_select(over, cap, rounded, "capped_ms")?
                    .into_int_value();
                b.build_int_truncate(capped, self.int, "poll_timeout")?
            }
            None => self.constant(-1),
        };
        let short = self.context.i16_type();
        b.build_store(pollfd, pollfd_type.const_zero())?;
        b.build_store(pollfd, descriptor)?;
        b.build_store(
            self.byte_slot(b, pollfd, POLLFD_EVENTS_OFFSET)?,
            short.const_int(events as u64, false),
        )?;
        let nfds = self
            .timing
            .poll
            .get_type()
            .get_param_types()
            .get(1)
            .expect("poll nfds parameter")
            .into_int_type();
        let count = self.call(
            b,
            self.timing.poll,
            &[
                pollfd.into(),
                nfds.const_int(1, false).into(),
                timeout.into(),
            ],
            "poll",
        )?;
        let error =
            b.build_int_compare(IntPredicate::SLT, count, self.constant(0), "poll_error")?;
        b.build_conditional_branch(error, poll_failed, polled)?;

        b.position_at_end(poll_failed);
        let errno = self.errno_value(b)?;
        let interrupted = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::EINTR),
            "poll_interrupted",
        )?;
        b.build_conditional_branch(interrupted, head, failed)?;

        // 0 为宿主计时到期或分段等待的一段结束：回到循环头重读时钟。
        b.position_at_end(polled);
        let none = b.build_int_compare(IntPredicate::EQ, count, self.constant(0), "poll_none")?;
        b.build_conditional_branch(none, head, returned)?;
        b.position_at_end(returned);
        b.build_unconditional_branch(ready)?;
        b.position_at_end(ready);
        Ok(head)
    }

    /// 带时限 helper 的公共前奏：`deadline` 为截止时间形参的下标（无时限时为 `None`，原样返回
    /// `attempt`）。带时限时把 `attempt` 改为跳入等待循环，到期返回 -11、等待失败按 errno 返回，并返回
    /// 就绪块（调用方在其中做系统调用）与循环头（EAGAIN／EINTR 时回跳）。
    #[allow(clippy::type_complexity)]
    pub(super) fn timed_prelude(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        attempt: BasicBlock<'ctx>,
        descriptor: IntValue<'ctx>,
        events: i16,
        deadline: Option<u32>,
    ) -> Result<(BasicBlock<'ctx>, Option<BasicBlock<'ctx>>), LlvmAdapterError> {
        let Some(index) = deadline else {
            return Ok((attempt, None));
        };
        let deadline = function
            .get_nth_param(index)
            .expect("deadline parameter")
            .into_int_value();
        let timed_out = self.context.append_basic_block(function, "timed_out");
        let wait_failed = self.context.append_basic_block(function, "wait_failed");
        b.position_at_end(attempt);
        let head = self.emit_wait(
            b,
            function,
            descriptor,
            events,
            Some(deadline),
            (timed_out, wait_failed),
        )?;
        let ready = b.get_insert_block().expect("wait ready block");
        b.position_at_end(attempt);
        b.build_unconditional_branch(head)?;
        b.position_at_end(timed_out);
        self.return_status(b, self.constant(TIMED_OUT))?;
        b.position_at_end(wait_failed);
        let status = self.status_from_errno(b)?;
        self.return_status(b, status)?;
        Ok((ready, Some(head)))
    }

    /// 系统调用返回负值后：errno 属于 `retry`（EINTR 与 EAGAIN／EWOULDBLOCK）时跳回循环头，否则按
    /// `overrides` 分类返回状态码。
    pub(super) fn retry_on_would_block(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        head: BasicBlock<'ctx>,
        overrides: &[(i32, i32)],
    ) -> Result<(), LlvmAdapterError> {
        let give_up = self.context.append_basic_block(function, "give_up");
        let retry = self.would_block(b)?;
        b.build_conditional_branch(retry, head, give_up)?;
        b.position_at_end(give_up);
        let status = self.status_from_errno_with(b, overrides)?;
        self.return_status(b, status)
    }

    /// 当前 errno 是否为 EINTR、EAGAIN 或 EWOULDBLOCK（两宿主上后二者同值，仍逐个比较）。
    pub(super) fn would_block(
        &self,
        b: &Builder<'ctx>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let errno = self.errno_value(b)?;
        let mut hit = self.context.bool_type().const_zero();
        for code in [libc::EINTR, libc::EAGAIN, libc::EWOULDBLOCK] {
            let same =
                b.build_int_compare(IntPredicate::EQ, errno, self.constant(code), "retry")?;
            hit = b.build_or(hit, same, "retry_any")?;
        }
        Ok(hit)
    }

    /// 带时限发送的就绪块（SPEC-1034 §3.2，SPEC-1044 的 UDP 发送复用）：XNU 的 send／sendto 不理会
    /// `MSG_DONTWAIT`，所以在这一次发送前后临时打开 `O_NONBLOCK`，成功、EAGAIN 与失败的每条路径都恢复
    /// 原标志（两宿主同一路径）。`emit` 生成发送调用并返回计数。失败时先把 errno 按 `overrides` 分类
    /// （fcntl 会改写 errno），恢复标志后 EINTR／EAGAIN／EWOULDBLOCK 回到循环头 `head`，其余返回该状态；
    /// 读写标志失败时按 fcntl 的 errno 返回（描述符状态未知，只可能是并发关闭造成的 EBADF）。返回计数，
    /// builder 位于恢复标志后的成功块。
    pub(super) fn emit_nonblocking_send(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        descriptor: IntValue<'ctx>,
        head: BasicBlock<'ctx>,
        overrides: &[(i32, i32)],
        emit: impl FnOnce(&Builder<'ctx>) -> Result<IntValue<'ctx>, LlvmAdapterError>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let block = |name| self.context.append_basic_block(function, name);
        let flags_failed = block("flags_failed");
        let original = self.file_flags(b, function, descriptor, flags_failed)?;
        let nonblocking = b.build_or(
            original,
            self.constant(libc::O_NONBLOCK),
            "send_nonblocking",
        )?;
        self.set_file_flags(b, function, descriptor, nonblocking, flags_failed)?;
        let count = emit(b)?;
        let refused = block("send_failed");
        let restored = block("send_restored");
        let restore_failed = block("restore_failed");
        let error = b.build_int_compare(
            IntPredicate::SLT,
            count,
            self.long.const_zero(),
            "send_error",
        )?;
        b.build_conditional_branch(error, refused, restored)?;

        b.position_at_end(flags_failed);
        let status = self.status_from_errno(b)?;
        self.return_status(b, status)?;

        b.position_at_end(refused);
        let errno = self.errno_value(b)?;
        let retry = self.would_block(b)?;
        let status = self.status_from_code_with(b, errno, overrides)?;
        self.set_file_flags(b, function, descriptor, original, restore_failed)?;
        let give_up = block("give_up");
        b.build_conditional_branch(retry, head, give_up)?;
        b.position_at_end(give_up);
        self.return_status(b, status)?;

        b.position_at_end(restore_failed);
        let status = self.status_from_errno(b)?;
        self.return_status(b, status)?;

        b.position_at_end(restored);
        self.set_file_flags(b, function, descriptor, original, restore_failed)?;
        Ok(count)
    }

    /// 打开或清除描述符的 `O_NONBLOCK`（`F_GETFL` 后 `F_SETFL`）；任一失败跳到 `failed`。返回时 builder
    /// 位于成功块。
    pub(super) fn set_nonblocking(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        descriptor: IntValue<'ctx>,
        enable: bool,
        failed: BasicBlock<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let flags = self.file_flags(b, function, descriptor, failed)?;
        let updated = if enable {
            b.build_or(flags, self.constant(libc::O_NONBLOCK), "nonblocking")?
        } else {
            b.build_and(flags, self.constant(!libc::O_NONBLOCK), "blocking")?
        };
        self.set_file_flags(b, function, descriptor, updated, failed)
    }

    /// `fcntl(fd, F_GETFL)`：失败（errno 已设）跳到 `failed`；返回文件状态标志，builder 位于成功块。
    pub(super) fn file_flags(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        descriptor: IntValue<'ctx>,
        failed: BasicBlock<'ctx>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let flags = self.call(
            b,
            self.fcntl,
            &[descriptor.into(), self.constant(libc::F_GETFL).into()],
            "fl_flags",
        )?;
        let got = self.context.append_basic_block(function, "fl_got");
        let error =
            b.build_int_compare(IntPredicate::SLT, flags, self.constant(0), "getfl_error")?;
        b.build_conditional_branch(error, failed, got)?;
        b.position_at_end(got);
        Ok(flags)
    }

    /// `fcntl(fd, F_SETFL, flags)`：失败（errno 已设）跳到 `failed`；返回时 builder 位于成功块。
    pub(super) fn set_file_flags(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        descriptor: IntValue<'ctx>,
        flags: IntValue<'ctx>,
        failed: BasicBlock<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let set = self.call(
            b,
            self.fcntl,
            &[
                descriptor.into(),
                self.constant(libc::F_SETFL).into(),
                flags.into(),
            ],
            "fl_set",
        )?;
        let done = self.context.append_basic_block(function, "fl_done");
        let error = b.build_int_compare(IntPredicate::SLT, set, self.constant(0), "setfl_error")?;
        b.build_conditional_branch(error, failed, done)?;
        b.position_at_end(done);
        Ok(())
    }

    /// 读 `SO_ERROR`：`getsockopt` 失败（errno 已设）跳到 `failed`；返回待处理的错误码（0 为无错误）。
    pub(super) fn pending_socket_error(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        descriptor: IntValue<'ctx>,
        failed: BasicBlock<'ctx>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let value = entry_alloca(b, self.int, "so_error")?;
        b.build_store(value, self.constant(0))?;
        let size = entry_alloca(b, self.int, "so_error_length")?;
        b.build_store(size, self.constant(4))?;
        let result = self.call(
            b,
            self.timing.getsockopt,
            &[
                descriptor.into(),
                self.constant(libc::SOL_SOCKET).into(),
                self.constant(libc::SO_ERROR).into(),
                value.into(),
                size.into(),
            ],
            "getsockopt",
        )?;
        let ok = self.context.append_basic_block(function, "so_error_read");
        let error = b.build_int_compare(
            IntPredicate::SLT,
            result,
            self.constant(0),
            "getsockopt_error",
        )?;
        b.build_conditional_branch(error, failed, ok)?;
        b.position_at_end(ok);
        Ok(b.build_load(self.int, value, "pending_error")?
            .into_int_value())
    }
}

#[cfg(test)]
#[path = "timed_tests.rs"]
mod tests;
