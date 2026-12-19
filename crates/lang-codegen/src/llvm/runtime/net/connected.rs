//! SPEC-1031（NET3）：`ConnectedUdpSocket` 的发送 helper（已连接、阻塞）。
//!
//! 平台无关的合同（Linux 与 macOS 共用）：
//! - `i64 koven.net.send(i64 fd, ptr data, i64 length, i32 start, i32 end)`：先检查
//!   `0 ≤ start ≤ end ≤ length`（越界返回 InvalidInput，不调用宿主；`net.ko` 已先检查一次，这里是纵深
//!   防御）。然后一次 `send` 把 `data[start, end)` 作为一个数据报发往 connect 设定的对端，只在 EINTR
//!   （宿主未发送）时重试；空区间也调用宿主并传一个有效的非空指针，发出零长度数据报。返回值等于区间
//!   长度时成功并返回该计数；其他非负计数返回 Other，不补发。EMSGSIZE 返回内部状态 -10（`net.ko` 归
//!   InvalidInput），ECONNREFUSED（此前报文被对端拒绝的挂起错误，ICMP 端口不可达）走公共表为
//!   ConnectionRefused，其余同公共表。Linux 带 `MSG_NOSIGNAL`（UDP 没有 SIGPIPE 路径，只为与 TCP 写
//!   一致）；macOS 不设标志、也不设 `SO_NOSIGPIPE`（同 NET2 的 UDP socket）。
//!
//! - SPEC-1044 `i64 koven.net.send_timed(i64 fd, ptr data, i64 length, i32 start, i32 end,
//!   i64 deadline)`：区间检查同上、先于时限；之后等 POLLOUT（截止时间已过时不调用 `poll`／`send`，直接
//!   返回 -11），就绪后一次带 `MSG_DONTWAIT` 的 send，前后临时打开 `O_NONBLOCK`（同 `write_timed`），
//!   EAGAIN 与 EINTR 回到等待、不重置截止时间。整报语义与 errno 分类同无时限形态；到期时未发出报文。
//!
//! 接收复用 NET2 的 `koven.net.receive_from`（已连接 socket 的 `recvmsg` 同样填写来源端点，即对端），
//! 对端查询复用 `koven.net.peer_addr`。helper 不保留指针，不改变数组长度。

use super::*;

impl<'ctx> Natives<'ctx> {
    /// `i64 koven.net.send(i64 fd, ptr data, i64 length, i32 start, i32 end)`，或 SPEC-1044 的
    /// `i64 koven.net.send_timed(..., i64 deadline)`。
    pub(super) fn define_send(
        &self,
        llvm: &LlvmModule<'ctx>,
        timed: bool,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let pointer = self.context.ptr_type(AddressSpace::default());
        let mut parameters: Vec<inkwell::types::BasicMetadataTypeEnum<'ctx>> = vec![
            long.into(),
            pointer.into(),
            long.into(),
            int.into(),
            int.into(),
        ];
        if timed {
            parameters.push(long.into());
        }
        let function = self.function(
            llvm,
            if timed {
                "koven.net.send_timed"
            } else {
                "koven.net.send"
            },
            long.fn_type(&parameters, false),
        );
        let param = |index: u32| function.get_nth_param(index).expect("send parameter");
        let descriptor = param(0).into_int_value();
        let data = param(1).into_pointer_value();
        let length = param(2).into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let attempt = block("attempt");
        let returned = block("returned");
        let short = block("short_send");
        let sent = block("sent");

        b.position_at_end(entry);
        // 零长度报文的有效非空载荷指针（数组存储可能为空指针）。
        let placeholder = entry_alloca(b, self.byte, "empty_payload")?;
        let fd = b.build_int_truncate(descriptor, int, "fd")?;
        let (start, end) = self.check_range(
            b,
            function,
            length,
            param(3).into_int_value(),
            param(4).into_int_value(),
        )?;
        let span = b.build_int_sub(end, start, "range_length")?;
        // SAFETY: check_range proved 0 <= start <= end <= length.
        let base = unsafe { b.build_in_bounds_gep(self.byte, data, &[start], "range_base")? };
        let empty = b.build_int_compare(IntPredicate::EQ, span, long.const_zero(), "empty")?;
        let payload = b
            .build_select(empty, placeholder, base, "payload")?
            .into_pointer_value();
        b.build_unconditional_branch(attempt)?;

        #[cfg(target_os = "linux")]
        let flags = libc::MSG_NOSIGNAL;
        #[cfg(target_os = "macos")]
        let flags = 0;
        let overrides = [(libc::EMSGSIZE, DATAGRAM_TOO_LARGE)];
        let send = |b: &Builder<'ctx>, flags: i32| {
            self.call(
                b,
                self.send,
                &[
                    fd.into(),
                    payload.into(),
                    span.into(),
                    self.constant(flags).into(),
                ],
                "count",
            )
        };
        // SPEC-1044：带时限形态先等可写，就绪后一次不阻塞的 send；EAGAIN／EINTR 回到等待。
        let (call_block, retry) =
            self.timed_prelude(b, function, attempt, fd, libc::POLLOUT, timed.then_some(5))?;
        b.position_at_end(call_block);
        let count = match retry {
            Some(head) => {
                let count = self.emit_nonblocking_send(b, function, fd, head, &overrides, |b| {
                    send(b, flags | libc::MSG_DONTWAIT)
                })?;
                b.build_unconditional_branch(returned)?;
                count
            }
            None => {
                let count = send(b, flags)?;
                let error =
                    b.build_int_compare(IntPredicate::SLT, count, long.const_zero(), "send_error")?;
                let refused = block("send_failed");
                b.build_conditional_branch(error, refused, returned)?;
                b.position_at_end(refused);
                self.retry_on_interrupt_with(b, function, attempt, &overrides)?;
                count
            }
        };

        // 整报语义：宿主计数必须等于区间长度，否则不补发、报 Other。
        b.position_at_end(returned);
        let whole = b.build_int_compare(IntPredicate::EQ, count, span, "whole_datagram")?;
        b.build_conditional_branch(whole, sent, short)?;

        b.position_at_end(short);
        self.return_status(b, self.constant(OTHER))?;

        b.position_at_end(sent);
        b.build_return(Some(&count))?;
        Ok(function)
    }
}
