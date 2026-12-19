//! SPEC-0992（NET2）：`UdpSocket` 的数据报收发 helper（未连接、阻塞；Guide v0.93）。
//!
//! 平台无关的合同（Linux 与 macOS 共用；宿主差异只在 `msghdr` 布局与 socket 创建，由编译期 cfg 与
//! `libc` 的结构体偏移决定）：
//! - `i64 koven.net.send_to(i64 fd, ptr data, i64 length, i64 high, i64 low, i64 family_port)`：
//!   目标端点编码同 `tcp_open`（family 不是 4 或 6 返回 InvalidInput）。先 getsockname 读本端地址族，
//!   与目标族不同即返回 InvalidInput，不调用 sendto（各宿主对族不一致的 errno 不同：Linux 的 IPv4
//!   socket 报 EAFNOSUPPORT，仅 IPv6 socket 发往 IPv4 报 ENETUNREACH）。然后一次 sendto 发送整个
//!   数组，只在 EINTR（宿主未发送）时重试；长度 0 也调用宿主并传一个有效的非空指针，发出零长度
//!   数据报。返回值等于 length 时成功并返回该计数；其他非负计数返回 Other，不补发。EMSGSIZE 返回
//!   内部状态 -10（`net.ko` 归 InvalidInput），EAFNOSUPPORT 归 InvalidInput，其余同公共表。
//! - `i64 koven.net.receive_from(i64 fd, ptr data, i64 length, ptr raw, i64 raw_length)`：length ≤ 0
//!   或 raw_length < 24 时不调用宿主、不写任何数组，返回 InvalidInput（空数组若交给宿主会取走并
//!   丢弃整个报文）。否则一次 recvmsg 取走一个数据报写入 `data` 前缀，只在 EINTR 时重试；失败时宿主
//!   未写数组。成功先验证 `0 ≤ n ≤ length`（越界为 Other），再把 `msg_flags & MSG_TRUNC` 写入
//!   `raw[23]`（1 为截断），来源端点按 `local_addr` 的编码写入 `raw[0..23)`（含 scope，SPEC-1033）并返回
//!   n。来源地址长度不足为 Other，地址族不是 IPv4/IPv6 为 Unsupported：这两种情况报文已被取走，`data`
//!   前缀可能已被覆盖（Guide 13 数据报接收的明文例外；SPEC-1033 前带 scope 的 IPv6 来源也属此例外）。
//!   不使用 `recv(..., MSG_TRUNC)` 的 Linux 扩展。
//!
//! - SPEC-1031（NET3）`i64 koven.net.send_to_range(i64 fd, ptr data, i64 length, i32 start, i32 end,
//!   i64 high, i64 low, i64 family_port)`：先检查 `0 ≤ start ≤ end ≤ length`（越界返回 InvalidInput，
//!   不调用宿主），再把 `data[start, end)` 按 `send_to` 的规则整报发出（空区间发零长度数据报）。
//!
//! - SPEC-1034 `i64 koven.net.receive_from_timed(i64 fd, ptr data, i64 length, ptr raw, i64 raw_length,
//!   i64 deadline)`：空数组与地址数组检查先于时限；之后等 POLLIN（截止时间已过时不调用 `poll`／
//!   `recvmsg`，直接返回 -11），就绪后一次带 `MSG_DONTWAIT` 的 recvmsg，EAGAIN 与 EINTR 回到等待。到期时
//!   不取走报文、两个数组都不写。已连接 UDP 的接收复用同一 helper。
//!
//! - SPEC-1044 `i64 koven.net.send_to_timed(i64 fd, ptr data, i64 length, i32 start, i32 end, i64 high,
//!   i64 low, i64 family_port, i64 deadline)`：端点编码、区间与本端地址族检查同 `send_to_range`，都先于
//!   时限；之后等 POLLOUT（截止时间已过时不调用 `poll`／`sendto`，直接返回 -11），就绪后一次带
//!   `MSG_DONTWAIT` 的 sendto，前后临时打开 `O_NONBLOCK`（XNU 不理会 `MSG_DONTWAIT`，同 `write_timed`），
//!   EAGAIN 与 EINTR 回到等待、不重置截止时间。整报语义与 errno 分类同无时限形态；到期时未发出报文。
//!
//! 这些 helper 都不保留指针，不改变数组长度，不修改进程信号配置（UDP 没有 SIGPIPE 路径）。

use inkwell::types::BasicMetadataTypeEnum;

use super::*;

/// `raw` 的长度：23 字节端点编码（含 scope）加 1 字节截断标志。
const RECEIVE_RAW_SIZE: u64 = LOCAL_ADDR_SIZE + 1;
/// `struct iovec` 的大小与 `iov_len` 偏移；两宿主均为 `{ void *, size_t }`。
const IOVEC_SIZE: u32 = std::mem::size_of::<libc::iovec>() as u32;
const IOVEC_LENGTH_OFFSET: u64 = std::mem::offset_of!(libc::iovec, iov_len) as u64;

/// 结构体字段的位宽（`msg_iovlen` 在 Linux 为 `size_t`，macOS 为 `int`）。
const fn field_bits<T>(_: fn(&libc::msghdr) -> &T) -> u32 {
    (std::mem::size_of::<T>() * 8) as u32
}

impl<'ctx> Natives<'ctx> {
    /// `i64 koven.net.send_to(i64 fd, ptr data, i64 length, i64 high, i64 low, i64 family_port)`，或
    /// NET3 的 `i64 koven.net.send_to_range(i64 fd, ptr data, i64 length, i32 start, i32 end, i64 high,
    /// i64 low, i64 family_port)`：区间形态先检查 `0 ≤ start ≤ end ≤ length`（越界返回 InvalidInput，
    /// 不调用宿主），再把 `data[start, end)` 当作整个数组发送。SPEC-1044 的带时限形态
    /// `koven.net.send_to_timed` 在区间形态的形参后再取 `i64 deadline`。
    pub(super) fn define_send_to(
        &self,
        llvm: &LlvmModule<'ctx>,
        ranged: bool,
        timed: bool,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        debug_assert!(ranged || !timed, "timed sends are ranged");
        let (int, long) = (self.int, self.long);
        let pointer = self.context.ptr_type(AddressSpace::default());
        let mut parameters: Vec<BasicMetadataTypeEnum<'ctx>> =
            vec![long.into(), pointer.into(), long.into()];
        if ranged {
            parameters.push(int.into());
            parameters.push(int.into());
        }
        parameters.push(long.into());
        parameters.push(long.into());
        parameters.push(long.into());
        if timed {
            parameters.push(long.into());
        }
        let function = self.function(
            llvm,
            match (ranged, timed) {
                (_, true) => "koven.net.send_to_timed",
                (true, false) => "koven.net.send_to_range",
                (false, false) => "koven.net.send_to",
            },
            long.fn_type(&parameters, false),
        );
        let param = |index: u32| function.get_nth_param(index).expect("send_to parameter");
        let address = if ranged { 5 } else { 3 };
        let descriptor = param(0).into_int_value();
        let data = param(1).into_pointer_value();
        let length = param(2).into_int_value();
        let high = param(address).into_int_value();
        let low = param(address + 1).into_int_value();
        let family_port = param(address + 2).into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let Endpoint {
            storage,
            domain,
            length: address_length,
            ..
        } = self.encode_endpoint(b, function, high, low, family_port)?;
        // 区间形态：越界在任何系统调用之前返回；之后 `data`／`length` 指区间本身。
        let (data, length) = if ranged {
            let (start, end) = self.check_range(
                b,
                function,
                length,
                param(3).into_int_value(),
                param(4).into_int_value(),
            )?;
            // SAFETY: check_range proved 0 <= start <= end <= length.
            let base = unsafe { b.build_in_bounds_gep(self.byte, data, &[start], "range_base")? };
            (base, b.build_int_sub(end, start, "range_length")?)
        } else {
            (data, length)
        };
        let local = entry_alloca(b, self.storage, "local_sockaddr")?;
        let local_size = entry_alloca(b, int, "local_sockaddr_length")?;
        let query_failed = block("query_failed");
        let queried = block("queried");
        let mismatch = block("family_mismatch");
        let attempt = block("attempt");
        let returned = block("returned");
        let short = block("short_send");
        let sent = block("sent");

        let fd = b.build_int_truncate(descriptor, int, "fd")?;
        b.build_store(local, self.storage.const_zero())?;
        b.build_store(local_size, int.const_int(STORAGE_SIZE as u64, false))?;
        let named = self.call(
            b,
            self.getsockname,
            &[fd.into(), local.into(), local_size.into()],
            "local_named",
        )?;
        let error =
            b.build_int_compare(IntPredicate::SLT, named, self.constant(0), "query_error")?;
        b.build_conditional_branch(error, query_failed, queried)?;

        b.position_at_end(query_failed);
        let status = self.status_from_errno(b)?;
        self.return_status(b, status)?;

        b.position_at_end(queried);
        let local_family = self.load_family(b, local)?;
        let same = b.build_int_compare(IntPredicate::EQ, local_family, domain, "same_family")?;
        // 零长度报文也交给宿主；数组存储可能为空指针，改传目标地址的有效存储。
        let empty = b.build_int_compare(IntPredicate::EQ, length, long.const_zero(), "empty")?;
        let payload = b
            .build_select(empty, storage, data, "payload")?
            .into_pointer_value();
        b.build_conditional_branch(same, attempt, mismatch)?;

        b.position_at_end(mismatch);
        self.return_status(b, self.constant(INVALID_INPUT))?;

        let overrides = [
            (libc::EAFNOSUPPORT, INVALID_INPUT),
            (libc::EMSGSIZE, DATAGRAM_TOO_LARGE),
        ];
        let send = |b: &Builder<'ctx>, flags: i32| {
            self.call(
                b,
                self.sendto,
                &[
                    fd.into(),
                    payload.into(),
                    length.into(),
                    self.constant(flags).into(),
                    storage.into(),
                    address_length.into(),
                ],
                "count",
            )
        };
        // SPEC-1044：带时限形态先等可写（截止时间形参在区间形态的 8 个形参之后），就绪后一次不阻塞的
        // sendto；EAGAIN／EINTR 回到等待。
        let (call_block, retry) =
            self.timed_prelude(b, function, attempt, fd, libc::POLLOUT, timed.then_some(8))?;
        b.position_at_end(call_block);
        let count = match retry {
            Some(head) => {
                let count = self.emit_nonblocking_send(b, function, fd, head, &overrides, |b| {
                    send(b, libc::MSG_DONTWAIT)
                })?;
                b.build_unconditional_branch(returned)?;
                count
            }
            None => {
                let count = send(b, 0)?;
                let error = b.build_int_compare(
                    IntPredicate::SLT,
                    count,
                    long.const_zero(),
                    "sendto_error",
                )?;
                let refused = block("sendto_failed");
                b.build_conditional_branch(error, refused, returned)?;
                b.position_at_end(refused);
                self.retry_on_interrupt_with(b, function, attempt, &overrides)?;
                count
            }
        };

        // 整报语义：宿主计数必须等于数组长度，否则不补发、报 Other。
        b.position_at_end(returned);
        let whole = b.build_int_compare(IntPredicate::EQ, count, length, "whole_datagram")?;
        b.build_conditional_branch(whole, sent, short)?;

        b.position_at_end(short);
        self.return_status(b, self.constant(OTHER))?;

        b.position_at_end(sent);
        b.build_return(Some(&count))?;
        Ok(function)
    }

    /// `i64 koven.net.receive_from(i64 fd, ptr data, i64 length, ptr raw, i64 raw_length)`。
    pub(super) fn define_receive_from(
        &self,
        llvm: &LlvmModule<'ctx>,
        timed: bool,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let pointer = self.context.ptr_type(AddressSpace::default());
        let mut parameters: Vec<BasicMetadataTypeEnum<'ctx>> = vec![
            long.into(),
            pointer.into(),
            long.into(),
            pointer.into(),
            long.into(),
        ];
        if timed {
            parameters.push(long.into());
        }
        let function = self.function(
            llvm,
            if timed {
                "koven.net.receive_from_timed"
            } else {
                "koven.net.receive_from"
            },
            long.fn_type(&parameters, false),
        );
        let param = |index: u32| {
            function
                .get_nth_param(index)
                .expect("receive_from parameter")
        };
        let descriptor = param(0).into_int_value();
        let data = param(1).into_pointer_value();
        let length = param(2).into_int_value();
        let raw = param(3).into_pointer_value();
        let raw_length = param(4).into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let invalid = block("invalid");
        let prepare = block("prepare");
        let attempt = block("attempt");
        let refused = block("recvmsg_failed");
        let received = block("received");
        let overrun = block("overrun");
        let accepted = block("accepted");
        let short_name = block("short_name");
        let named = block("named");
        let unsupported = block("unsupported");

        // 空数组或地址数组过短：不调用宿主，不取走报文，不写数组。
        b.position_at_end(entry);
        let empty = b.build_int_compare(IntPredicate::SLE, length, long.const_zero(), "empty")?;
        let raw_short = b.build_int_compare(
            IntPredicate::SLT,
            raw_length,
            long.const_int(RECEIVE_RAW_SIZE, false),
            "raw_short",
        )?;
        let rejected = b.build_or(empty, raw_short, "rejected")?;
        b.build_conditional_branch(rejected, invalid, prepare)?;

        b.position_at_end(invalid);
        self.return_status(b, self.constant(INVALID_INPUT))?;

        // msghdr：来源写入 sockaddr_storage，单个 iovec 指向调用方数组；无控制消息。
        b.position_at_end(prepare);
        let fd = b.build_int_truncate(descriptor, int, "fd")?;
        let storage = entry_alloca(b, self.storage, "source_sockaddr")?;
        let iovec_type = self.byte.array_type(IOVEC_SIZE);
        let iovec = entry_alloca(b, iovec_type, "iovec")?;
        let header_type = self
            .byte
            .array_type(std::mem::size_of::<libc::msghdr>() as u32);
        let header = entry_alloca(b, header_type, "msghdr")?;
        b.build_store(iovec, iovec_type.const_zero())?;
        b.build_store(iovec, data)?;
        b.build_store(self.byte_slot(b, iovec, IOVEC_LENGTH_OFFSET)?, length)?;
        b.build_unconditional_branch(attempt)?;

        // SPEC-1034：带时限形态先等可读；每次尝试重置 msghdr（宿主会改写 msg_namelen 与 msg_flags）。
        let (call_block, retry) =
            self.timed_prelude(b, function, attempt, fd, libc::POLLIN, timed.then_some(5))?;
        b.position_at_end(call_block);
        b.build_store(storage, self.storage.const_zero())?;
        b.build_store(header, header_type.const_zero())?;
        let field = |offset: usize| self.byte_slot(b, header, offset as u64);
        b.build_store(
            field(std::mem::offset_of!(libc::msghdr, msg_name))?,
            storage,
        )?;
        b.build_store(
            field(std::mem::offset_of!(libc::msghdr, msg_namelen))?,
            int.const_int(STORAGE_SIZE as u64, false),
        )?;
        b.build_store(field(std::mem::offset_of!(libc::msghdr, msg_iov))?, iovec)?;
        let iovlen_type = match field_bits(|header| &header.msg_iovlen) {
            32 => int,
            _ => long,
        };
        b.build_store(
            field(std::mem::offset_of!(libc::msghdr, msg_iovlen))?,
            iovlen_type.const_int(1, false),
        )?;
        let count = self.call(
            b,
            self.recvmsg,
            &[
                fd.into(),
                header.into(),
                self.constant(if timed { libc::MSG_DONTWAIT } else { 0 })
                    .into(),
            ],
            "count",
        )?;
        let error =
            b.build_int_compare(IntPredicate::SLT, count, long.const_zero(), "recvmsg_error")?;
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

        // 截断标志与来源长度都取自同一次 recvmsg。
        b.position_at_end(accepted);
        let flags = b
            .build_load(
                int,
                field(std::mem::offset_of!(libc::msghdr, msg_flags))?,
                "msg_flags",
            )?
            .into_int_value();
        let truncated = b.build_and(flags, self.constant(libc::MSG_TRUNC), "trunc_bit")?;
        let truncated =
            b.build_int_compare(IntPredicate::NE, truncated, self.constant(0), "truncated")?;
        let flag = b.build_int_z_extend(truncated, self.byte, "truncated_byte")?;
        b.build_store(self.byte_slot(b, raw, LOCAL_ADDR_SIZE)?, flag)?;
        let name_length = b
            .build_load(
                int,
                field(std::mem::offset_of!(libc::msghdr, msg_namelen))?,
                "msg_namelen",
            )?
            .into_int_value();
        let family = self.load_family(b, storage)?;
        let is_v6 = b.build_int_compare(
            IntPredicate::EQ,
            family,
            self.constant(libc::AF_INET6),
            "source_is_v6",
        )?;
        let needed = b
            .build_select(
                is_v6,
                int.const_int(IPV6_SIZE, false),
                int.const_int(IPV4_SIZE, false),
                "needed_name",
            )?
            .into_int_value();
        let too_short =
            b.build_int_compare(IntPredicate::ULT, name_length, needed, "name_too_short")?;
        b.build_conditional_branch(too_short, short_name, named)?;

        b.position_at_end(short_name);
        self.return_status(b, self.constant(OTHER))?;

        b.position_at_end(unsupported);
        self.return_status(b, self.constant(UNSUPPORTED))?;

        b.position_at_end(named);
        self.emit_raw_address(b, function, storage, raw, count, unsupported)?;
        Ok(function)
    }
}
