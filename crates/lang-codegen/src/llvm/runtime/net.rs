//! SPEC-0927：`koven.net` 的宿主 socket 适配层（Guide 13 网络 owner）。
//!
//! 按 Z3，socket 相关的系统接口只在本模块声明。三个 helper 除 `local_addr` 的借用数组外只收发标量：
//! - `i64 koven.net.tcp_open(i64 high, i64 low, i64 family_port)`：端点字 `family_port` 的位 0..16 为
//!   端口、位 16..32 为 family（4 或 6）、位 32..64 为 IPv6 scope id（SPEC-1033，写入 `sin6_scope_id`；
//!   IPv4 时须为 0，否则 InvalidInput）；socket、`SO_REUSEADDR`、IPv6 时 `IPV6_V6ONLY`、bind、
//!   `listen(SOMAXCONN)`。成功返回描述符；任一步失败时先关闭已创建的描述符，再返回负状态码。
//! - `i32 koven.net.local_addr(i64 fd, ptr raw, i64 length)`：一次 getsockname，把完整本端地址写入
//!   调用方独占借用的字节数组：`raw[0]` 为 4 或 6，`raw[1..3]` 为网络序端口，`raw[3..19)` 为网络序地址
//!   （IPv4 只用前 4 字节），`raw[19..23)` 为网络序 IPv6 scope id（IPv4 与无 scope 时为 0；SPEC-1033
//!   前带 scope 的地址报 Unsupported）。成功返回 0，失败返回负状态码；数组短于 23 字节时不做系统调用
//!   并返回 InvalidInput。不保留指针。
//! - `i32 koven.net.close(i64 fd)`：恰好一次宿主 close，不对 EINTR 重试（描述符数字可能已被复用）；
//!   `NetHandle` 的 drop glue 调用它并丢弃结果。
//! - NET1 的 `koven.net.tcp_connect` 与 `koven.net.accept` 见 [`stream`]；`read`、`write`、
//!   `shutdown_write` 见 [`io`]；`koven.net.peer_addr` 与 `local_addr` 同一编码，改用 getpeername。
//!
//! - SPEC-0992（NET2）的 `koven.net.udp_open`、`send_to` 与 `receive_from` 见 [`datagram`]。
//! - SPEC-1031（NET3）：`koven.net.udp_connect` 由 `define_open` 生成（同 `udp_open`，bind 换成一次
//!   connect）；区间形态 `write_range`、`read_range` 见 [`io`]，`send_to_range` 见 [`datagram`]，已连接
//!   发送 `send` 见 [`connected`]。
//! - SPEC-1032（NET3）的 `koven.net.resolve`（`getaddrinfo`／`freeaddrinfo`）见 [`resolve`]。
//! - SPEC-1034（NET3 超时运行时）：`koven.net.deadline` 与 `poll` 等待循环见 [`deadline`]；带时限的
//!   `tcp_connect_timed`、`accept_timed`、`read_timed`、`write_timed`、`receive_from_timed` 与无时限形态
//!   由同一生成函数产出。监听器创建时即设 `O_NONBLOCK`，无时限 accept 走无截止时间的同一等待循环。
//!
//! 负状态码与 `koven/net/net.ko` 的 `NetErrorKind` 顺序一致；未列出的 errno 均为 Other，
//! 原始 errno 不是分支合同。NET1 追加 -7 ConnectionRefused（ECONNREFUSED）、-8 ConnectionReset
//! （ECONNRESET）、-9 BrokenPipe（EPIPE）；ECONNABORTED、ENOTCONN、EHOSTUNREACH、ENETUNREACH 仍为 Other。
//! NET2 追加内部状态 -10（数据报过大，EMSGSIZE），`net.ko` 映射为 InvalidInput，不新增公开 case。
//! NET3 追加 -12 HostNotFound 与只由 `resolve` 产生的内部状态 -13..-16（解析暂时失败、名字服务器失败、
//! 内存不足、系统错误，`net.ko` 均公开为 Other）。SPEC-1034 追加 -11 TimedOut（调用方给定的截止时间
//! 已到）；宿主自己报告的 ETIMEDOUT 仍为 Other。SPEC-1033 把 ENODEV 与 ENXIO（scope id 指向不存在的
//! 接口）归入 AddressNotAvailable。

use inkwell::{
    types::{ArrayType, FunctionType},
    values::IntValue,
};

use super::stdout_write::{ERRNO_ACCESSOR, declare};
use super::*;
use crate::llvm::stack_slot::entry_alloca;

mod connected;
mod datagram;
mod deadline;
mod io;
mod resolve;
mod stream;

const INVALID_INPUT: i32 = -1;
const ADDRESS_IN_USE: i32 = -2;
const ADDRESS_NOT_AVAILABLE: i32 = -3;
const PERMISSION_DENIED: i32 = -4;
const UNSUPPORTED: i32 = -5;
const OTHER: i32 = -6;
const CONNECTION_REFUSED: i32 = -7;
const CONNECTION_RESET: i32 = -8;
const BROKEN_PIPE: i32 = -9;
/// NET2 内部状态：数据报超过宿主上限（EMSGSIZE）；公开分类为 InvalidInput。
const DATAGRAM_TOO_LARGE: i32 = -10;
/// SPEC-1034：调用方给定的截止时间已到；`net.ko` 映射为 `NetErrorKind.TimedOut`。
const TIMED_OUT: i32 = -11;

/// `sockaddr_storage` 的大小；两宿主均为 128 字节，足以容纳 `sockaddr_in6`。
const STORAGE_SIZE: u32 = 128;
const IPV4_SIZE: u64 = 16;
const IPV6_SIZE: u64 = 28;
/// `sockaddr_in6.sin6_scope_id` 的偏移（两宿主相同，Linux 实测）；编译期按 libc 结构体核对。
const SCOPE_OFFSET: u64 = 24;
const _: () =
    assert!(std::mem::offset_of!(libc::sockaddr_in6, sin6_scope_id) == SCOPE_OFFSET as usize);
const _: () = assert!(std::mem::size_of::<libc::sockaddr_in6>() == IPV6_SIZE as usize);
/// 不含 scope 的端点编码长度：family、2 字节端口、16 字节 IPv6 地址；也是 `resolve` 的条目长度。
const ENDPOINT_SIZE: u64 = 19;
/// `netLocalAddr` 地址数组的最小长度：端点编码加 4 字节网络序 IPv6 scope id（SPEC-1033）。
const LOCAL_ADDR_SIZE: u64 = ENDPOINT_SIZE + 4;

/// 已定义的网络 helper；adapter 与 drop glue 只经由这些函数访问宿主。
pub(in crate::llvm) struct NetRuntime<'ctx> {
    pub(in crate::llvm) tcp_open: FunctionValue<'ctx>,
    pub(in crate::llvm) local_addr: FunctionValue<'ctx>,
    pub(in crate::llvm) close: FunctionValue<'ctx>,
    /// NET1：`i64 koven.net.tcp_connect(i64 high, i64 low, i64 family_port)`。
    pub(in crate::llvm) tcp_connect: FunctionValue<'ctx>,
    /// NET1：`i64 koven.net.accept(i64 fd)`。
    pub(in crate::llvm) accept: FunctionValue<'ctx>,
    /// NET1：`i64 koven.net.read(i64 fd, ptr data, i64 length)`。
    pub(in crate::llvm) read: FunctionValue<'ctx>,
    /// NET1：`i64 koven.net.write(i64 fd, ptr data, i64 length, i32 offset)`。
    pub(in crate::llvm) write: FunctionValue<'ctx>,
    /// NET1：`i32 koven.net.shutdown_write(i64 fd)`。
    pub(in crate::llvm) shutdown_write: FunctionValue<'ctx>,
    /// NET1：`i32 koven.net.peer_addr(i64 fd, ptr raw, i64 length)`。
    pub(in crate::llvm) peer_addr: FunctionValue<'ctx>,
    /// NET2：`i64 koven.net.udp_open(i64 high, i64 low, i64 family_port)`。
    pub(in crate::llvm) udp_open: FunctionValue<'ctx>,
    /// NET2：`i64 koven.net.send_to(i64 fd, ptr data, i64 length, i64 high, i64 low, i64 family_port)`。
    pub(in crate::llvm) send_to: FunctionValue<'ctx>,
    /// NET2：`i64 koven.net.receive_from(i64 fd, ptr data, i64 length, ptr raw, i64 raw_length)`。
    pub(in crate::llvm) receive_from: FunctionValue<'ctx>,
    /// NET3：`i64 koven.net.write_range(i64 fd, ptr data, i64 length, i32 start, i32 end)`。
    pub(in crate::llvm) write_range: FunctionValue<'ctx>,
    /// NET3：`i64 koven.net.read_range(i64 fd, ptr data, i64 length, i32 start, i32 end)`。
    pub(in crate::llvm) read_range: FunctionValue<'ctx>,
    /// NET3：`i64 koven.net.send_to_range(i64 fd, ptr data, i64 length, i32 start, i32 end, i64 high,
    /// i64 low, i64 family_port)`。
    pub(in crate::llvm) send_to_range: FunctionValue<'ctx>,
    /// NET3：`i64 koven.net.udp_connect(i64 high, i64 low, i64 family_port)`。
    pub(in crate::llvm) udp_connect: FunctionValue<'ctx>,
    /// NET3：`i64 koven.net.send(i64 fd, ptr data, i64 length, i32 start, i32 end)`。
    pub(in crate::llvm) send: FunctionValue<'ctx>,
    /// NET3：`i64 koven.net.resolve(ptr host, i64 host_len, ptr raw, i64 raw_len)`。
    pub(in crate::llvm) resolve: FunctionValue<'ctx>,
    /// SPEC-1034：`i64 koven.net.deadline(i64 timeout_ns)`。
    pub(in crate::llvm) deadline: FunctionValue<'ctx>,
    /// SPEC-1034：`i64 koven.net.tcp_connect_timed(i64 high, i64 low, i64 family_port, i64 deadline)`。
    pub(in crate::llvm) tcp_connect_timed: FunctionValue<'ctx>,
    /// SPEC-1034：`i64 koven.net.accept_timed(i64 fd, i64 deadline)`。
    pub(in crate::llvm) accept_timed: FunctionValue<'ctx>,
    /// SPEC-1034：`i64 koven.net.read_timed(i64 fd, ptr data, i64 length, i32 start, i32 end, i64 deadline)`。
    pub(in crate::llvm) read_timed: FunctionValue<'ctx>,
    /// SPEC-1034：`i64 koven.net.write_timed(...)`，形参同 `read_timed`。
    pub(in crate::llvm) write_timed: FunctionValue<'ctx>,
    /// SPEC-1034：`i64 koven.net.receive_from_timed(i64 fd, ptr data, i64 length, ptr raw,
    /// i64 raw_length, i64 deadline)`。
    pub(in crate::llvm) receive_from_timed: FunctionValue<'ctx>,
}

/// `define_open` 生成的 socket 种类。
#[derive(Clone, Copy, PartialEq, Eq)]
enum SocketKind {
    /// NET0 TCP 监听器：`SO_REUSEADDR`、bind、listen。
    Listener,
    /// NET2 UDP socket：只 bind，不设地址复用。
    Datagram,
    /// NET3 已连接 UDP socket：选项同 `Datagram`，以一次 connect 代替 bind（宿主同时分配本地端点）。
    ConnectedDatagram,
}

/// 已写入 `sockaddr` 的目标端点；`encode_endpoint` 返回时 builder 位于其后的公共块。
struct Endpoint<'ctx> {
    storage: PointerValue<'ctx>,
    domain: IntValue<'ctx>,
    length: IntValue<'ctx>,
    is_v6: IntValue<'ctx>,
}

struct Natives<'ctx> {
    context: &'ctx Context,
    int: IntType<'ctx>,
    long: IntType<'ctx>,
    byte: IntType<'ctx>,
    storage: ArrayType<'ctx>,
    socket: FunctionValue<'ctx>,
    setsockopt: FunctionValue<'ctx>,
    bind: FunctionValue<'ctx>,
    listen: FunctionValue<'ctx>,
    getsockname: FunctionValue<'ctx>,
    getpeername: FunctionValue<'ctx>,
    recv: FunctionValue<'ctx>,
    send: FunctionValue<'ctx>,
    /// NET2：`sendto` 与 `recvmsg`（取 `MSG_TRUNC` 截断标志）。
    sendto: FunctionValue<'ctx>,
    recvmsg: FunctionValue<'ctx>,
    shutdown: FunctionValue<'ctx>,
    close: FunctionValue<'ctx>,
    connect: FunctionValue<'ctx>,
    /// Linux 为 `accept4`（原子 CLOEXEC），macOS 为 `accept`。
    accept: FunctionValue<'ctx>,
    /// macOS 补 `FD_CLOEXEC`；两宿主切换 `O_NONBLOCK`（SPEC-1034）。
    fcntl: FunctionValue<'ctx>,
    errno: FunctionValue<'ctx>,
    timing: deadline::Timing<'ctx>,
}

impl<'ctx> NetRuntime<'ctx> {
    pub(in crate::llvm) fn define(
        context: &'ctx Context,
        llvm: &LlvmModule<'ctx>,
        size: IntType<'ctx>,
    ) -> Result<Self, LlvmAdapterError> {
        if size.get_bit_width() != 64 {
            return Err(LlvmAdapterError::Unsupported(
                "networking requires a supported 64-bit native target".into(),
            ));
        }
        let int = context.i32_type();
        let long = context.i64_type();
        let pointer = context.ptr_type(AddressSpace::default());
        let natives = Natives {
            context,
            int,
            long,
            byte: context.i8_type(),
            storage: context.i8_type().array_type(STORAGE_SIZE),
            socket: declare(
                llvm,
                "socket",
                int.fn_type(&[int.into(), int.into(), int.into()], false),
            )?,
            setsockopt: declare(
                llvm,
                "setsockopt",
                int.fn_type(
                    &[
                        int.into(),
                        int.into(),
                        int.into(),
                        pointer.into(),
                        int.into(),
                    ],
                    false,
                ),
            )?,
            bind: declare(
                llvm,
                "bind",
                int.fn_type(&[int.into(), pointer.into(), int.into()], false),
            )?,
            listen: declare(
                llvm,
                "listen",
                int.fn_type(&[int.into(), int.into()], false),
            )?,
            getsockname: declare(
                llvm,
                "getsockname",
                int.fn_type(&[int.into(), pointer.into(), pointer.into()], false),
            )?,
            getpeername: declare(
                llvm,
                "getpeername",
                int.fn_type(&[int.into(), pointer.into(), pointer.into()], false),
            )?,
            recv: declare(
                llvm,
                "recv",
                long.fn_type(
                    &[int.into(), pointer.into(), long.into(), int.into()],
                    false,
                ),
            )?,
            send: declare(
                llvm,
                "send",
                long.fn_type(
                    &[int.into(), pointer.into(), long.into(), int.into()],
                    false,
                ),
            )?,
            sendto: declare(
                llvm,
                "sendto",
                long.fn_type(
                    &[
                        int.into(),
                        pointer.into(),
                        long.into(),
                        int.into(),
                        pointer.into(),
                        int.into(),
                    ],
                    false,
                ),
            )?,
            recvmsg: declare(
                llvm,
                "recvmsg",
                long.fn_type(&[int.into(), pointer.into(), int.into()], false),
            )?,
            shutdown: declare(
                llvm,
                "shutdown",
                int.fn_type(&[int.into(), int.into()], false),
            )?,
            close: declare(llvm, "close", int.fn_type(&[int.into()], false))?,
            connect: declare(
                llvm,
                "connect",
                int.fn_type(&[int.into(), pointer.into(), int.into()], false),
            )?,
            #[cfg(target_os = "linux")]
            accept: declare(
                llvm,
                "accept4",
                int.fn_type(
                    &[int.into(), pointer.into(), pointer.into(), int.into()],
                    false,
                ),
            )?,
            #[cfg(target_os = "macos")]
            accept: declare(
                llvm,
                "accept",
                int.fn_type(&[int.into(), pointer.into(), pointer.into()], false),
            )?,
            // fcntl 是变参函数；macOS 没有 SOCK_CLOEXEC，创建后再设置 FD_CLOEXEC。
            fcntl: declare(llvm, "fcntl", int.fn_type(&[int.into(), int.into()], true))?,
            errno: declare(llvm, ERRNO_ACCESSOR, pointer.fn_type(&[], false))?,
            timing: deadline::Timing::declare(context, llvm)?,
        };
        Ok(Self {
            tcp_open: natives.define_open(llvm, SocketKind::Listener)?,
            udp_open: natives.define_open(llvm, SocketKind::Datagram)?,
            udp_connect: natives.define_open(llvm, SocketKind::ConnectedDatagram)?,
            send_to: natives.define_send_to(llvm, false)?,
            send_to_range: natives.define_send_to(llvm, true)?,
            send: natives.define_send(llvm)?,
            receive_from: natives.define_receive_from(llvm, false)?,
            receive_from_timed: natives.define_receive_from(llvm, true)?,
            deadline: natives.define_deadline(llvm)?,
            resolve: natives.define_resolve(llvm)?,
            local_addr: natives.define_address_query(
                llvm,
                "koven.net.local_addr",
                natives.getsockname,
            )?,
            peer_addr: natives.define_address_query(
                llvm,
                "koven.net.peer_addr",
                natives.getpeername,
            )?,
            read: natives.define_read(llvm, false, false)?,
            read_range: natives.define_read(llvm, true, false)?,
            read_timed: natives.define_read(llvm, true, true)?,
            write: natives.define_write(llvm, false, false)?,
            write_range: natives.define_write(llvm, true, false)?,
            write_timed: natives.define_write(llvm, true, true)?,
            shutdown_write: natives.define_shutdown_write(llvm)?,
            close: natives.define_close(llvm)?,
            tcp_connect: natives.define_tcp_connect(llvm, false)?,
            tcp_connect_timed: natives.define_tcp_connect(llvm, true)?,
            accept: natives.define_accept(llvm, false)?,
            accept_timed: natives.define_accept(llvm, true)?,
        })
    }
}

impl<'ctx> Natives<'ctx> {
    fn function(
        &self,
        llvm: &LlvmModule<'ctx>,
        name: &str,
        ty: FunctionType<'ctx>,
    ) -> FunctionValue<'ctx> {
        llvm.add_function(name, ty, Some(Linkage::Internal))
    }

    fn constant(&self, value: i32) -> IntValue<'ctx> {
        self.int.const_int(value as u64, true)
    }

    fn call(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        arguments: &[BasicMetadataValueEnum<'ctx>],
        name: &str,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        match b
            .build_call(function, arguments, name)?
            .try_as_basic_value()
        {
            ValueKind::Basic(BasicValueEnum::IntValue(value)) => Ok(value),
            _ => Err(LlvmAdapterError::Build(format!(
                "{name} did not return an integer"
            ))),
        }
    }

    /// 读取 errno 并映射为负状态码。
    fn status_from_errno(&self, b: &Builder<'ctx>) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        self.status_from_errno_with(b, &[])
    }

    /// 同 `status_from_errno`，`overrides` 中的 `(errno, status)` 在公共表之后生效（只用于单个
    /// helper 的局部分类，例如 NET2 发送把 EAFNOSUPPORT 归为 InvalidInput）。
    fn status_from_errno_with(
        &self,
        b: &Builder<'ctx>,
        overrides: &[(i32, i32)],
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let errno = self.errno_value(b)?;
        self.status_from_code_with(b, errno, overrides)
    }

    /// 把给定的 errno 值（如 SPEC-1034 读出的 `SO_ERROR`）按公共表与 `overrides` 映射为负状态码。
    fn status_from_code_with(
        &self,
        b: &Builder<'ctx>,
        errno: IntValue<'ctx>,
        overrides: &[(i32, i32)],
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        // 后列的分类覆盖先列的；每个 errno 至多属于一类。
        let table: [(&[i32], i32); 8] = [
            (&[libc::EINVAL], INVALID_INPUT),
            (&[libc::EADDRINUSE], ADDRESS_IN_USE),
            // SPEC-1033：scope id 指向不存在的接口时宿主报 ENODEV（Linux bind）或 ENXIO（待 CI）。
            (
                &[libc::EADDRNOTAVAIL, libc::ENODEV, libc::ENXIO],
                ADDRESS_NOT_AVAILABLE,
            ),
            (&[libc::EACCES, libc::EPERM], PERMISSION_DENIED),
            (
                &[libc::EAFNOSUPPORT, libc::EPROTONOSUPPORT, libc::EOPNOTSUPP],
                UNSUPPORTED,
            ),
            (&[libc::ECONNREFUSED], CONNECTION_REFUSED),
            (&[libc::ECONNRESET], CONNECTION_RESET),
            (&[libc::EPIPE], BROKEN_PIPE),
        ];
        let mut status = self.constant(OTHER);
        let local = overrides
            .iter()
            .map(|(code, kind)| (std::slice::from_ref(code), *kind));
        for (codes, kind) in table.into_iter().chain(local) {
            for code in codes {
                let hit =
                    b.build_int_compare(IntPredicate::EQ, errno, self.constant(*code), "errno_is")?;
                status = b
                    .build_select(hit, self.constant(kind), status, "status")?
                    .into_int_value();
            }
        }
        Ok(status)
    }

    /// 在 `pointer + offset` 处按网络字节序写入 `value` 的低 `bytes` 字节。
    fn store_big_endian(
        &self,
        b: &Builder<'ctx>,
        base: PointerValue<'ctx>,
        offset: u64,
        value: IntValue<'ctx>,
        bytes: u64,
    ) -> Result<(), LlvmAdapterError> {
        for index in 0..bytes {
            let shift = (bytes - 1 - index) * 8;
            let shifted = b.build_right_shift(
                value,
                value.get_type().const_int(shift, false),
                false,
                "byte_shift",
            )?;
            let byte = b.build_int_truncate(shifted, self.byte, "byte")?;
            let slot = self.byte_slot(b, base, offset + index)?;
            b.build_store(slot, byte)?;
        }
        Ok(())
    }

    fn byte_slot(
        &self,
        b: &Builder<'ctx>,
        base: PointerValue<'ctx>,
        offset: u64,
    ) -> Result<PointerValue<'ctx>, LlvmAdapterError> {
        // SAFETY: every offset used by this module is below STORAGE_SIZE, inside the alloca, or
        // below LOCAL_ADDR_SIZE (RECEIVE_RAW_SIZE for the truncation flag) inside a caller array
        // whose length was checked first.
        Ok(unsafe {
            b.build_in_bounds_gep(
                self.byte,
                base,
                &[self.long.const_int(offset, false)],
                "sockaddr_byte",
            )?
        })
    }

    /// 写入地址族头：Linux 为 16 位 family；BSD 系为 `sa_len` 与 8 位 family。
    fn store_family(
        &self,
        b: &Builder<'ctx>,
        storage: PointerValue<'ctx>,
        family: i32,
        length: u64,
    ) -> Result<(), LlvmAdapterError> {
        #[cfg(target_os = "linux")]
        {
            let _ = length;
            let slot = self.byte_slot(b, storage, 0)?;
            b.build_store(
                slot,
                self.context.i16_type().const_int(family as u64, false),
            )?;
        }
        #[cfg(target_os = "macos")]
        {
            b.build_store(
                self.byte_slot(b, storage, 0)?,
                self.byte.const_int(length, false),
            )?;
            b.build_store(
                self.byte_slot(b, storage, 1)?,
                self.byte.const_int(family as u64, false),
            )?;
        }
        Ok(())
    }

    /// 读回地址族；返回宿主 `AF_*` 值。
    fn load_family(
        &self,
        b: &Builder<'ctx>,
        storage: PointerValue<'ctx>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        #[cfg(target_os = "linux")]
        let family = {
            let raw = b
                .build_load(
                    self.context.i16_type(),
                    self.byte_slot(b, storage, 0)?,
                    "family",
                )?
                .into_int_value();
            b.build_int_z_extend(raw, self.int, "family_int")?
        };
        #[cfg(target_os = "macos")]
        let family = {
            let raw = b
                .build_load(self.byte, self.byte_slot(b, storage, 1)?, "family")?
                .into_int_value();
            b.build_int_z_extend(raw, self.int, "family_int")?
        };
        Ok(family)
    }

    fn set_option(
        &self,
        b: &Builder<'ctx>,
        descriptor: IntValue<'ctx>,
        level: i32,
        option: i32,
        flag: PointerValue<'ctx>,
        name: &str,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        self.call(
            b,
            self.setsockopt,
            &[
                descriptor.into(),
                self.constant(level).into(),
                self.constant(option).into(),
                flag.into(),
                self.constant(4).into(),
            ],
            name,
        )
    }

    /// 在新函数的 entry 起把端点字 `family_port`（`scope << 32 | family << 16 | port`）与两个地址字
    /// 写入零初始化的 `sockaddr_storage`。family 不是 4 或 6、或 IPv4 带非零 scope 时直接返回
    /// `InvalidInput`；返回后 builder 位于两族汇合的块。scope 的合法性（非零、只用于链路本地地址）
    /// 由 `net.ko` 在调用前检查，这里只照写 `sin6_scope_id`。
    fn encode_endpoint(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        high: IntValue<'ctx>,
        low: IntValue<'ctx>,
        family_port: IntValue<'ctx>,
    ) -> Result<Endpoint<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let invalid = block("invalid_family");
        let v4 = block("ipv4");
        let v6 = block("ipv6");
        let create = block("create");

        b.position_at_end(entry);
        let storage = b.build_alloca(self.storage, "sockaddr")?;
        b.build_store(storage, self.storage.const_zero())?;
        let word = |value: u64| long.const_int(value, false);
        let shifted = b.build_right_shift(family_port, word(16), false, "family_bits")?;
        let family = b.build_and(shifted, word(0xffff), "family")?;
        let port = b.build_and(family_port, word(0xffff), "port")?;
        let scope_bits = b.build_right_shift(family_port, word(32), false, "scope_bits")?;
        let scope = b.build_int_truncate(scope_bits, int, "scope")?;
        let unscoped =
            b.build_int_compare(IntPredicate::EQ, scope, self.constant(0), "unscoped")?;
        let is_v4 = b.build_int_compare(IntPredicate::EQ, family, word(4), "is_v4")?;
        let is_v6 = b.build_int_compare(IntPredicate::EQ, family, word(6), "is_v6")?;
        let plain_v4 = b.build_and(is_v4, unscoped, "plain_v4")?;
        let not_v4 = block("not_v4");
        b.build_conditional_branch(plain_v4, v4, not_v4)?;
        b.position_at_end(not_v4);
        b.build_conditional_branch(is_v6, v6, invalid)?;

        b.position_at_end(invalid);
        b.build_return(Some(&long.const_int(INVALID_INPUT as u64, true)))?;

        // sockaddr_in：端口在偏移 2，地址在偏移 4。
        b.position_at_end(v4);
        self.store_family(b, storage, libc::AF_INET, IPV4_SIZE)?;
        self.store_big_endian(b, storage, 2, port, 2)?;
        self.store_big_endian(b, storage, 4, low, 4)?;
        b.build_unconditional_branch(create)?;

        // sockaddr_in6：端口在偏移 2，地址在偏移 8，scope id 在偏移 24（宿主字节序）；flowinfo 保持 0。
        b.position_at_end(v6);
        self.store_family(b, storage, libc::AF_INET6, IPV6_SIZE)?;
        self.store_big_endian(b, storage, 2, port, 2)?;
        self.store_big_endian(b, storage, 8, high, 8)?;
        self.store_big_endian(b, storage, 16, low, 8)?;
        b.build_store(self.byte_slot(b, storage, SCOPE_OFFSET)?, scope)?
            .set_alignment(1)
            .map_err(|error| LlvmAdapterError::Build(error.to_string()))?;
        b.build_unconditional_branch(create)?;

        b.position_at_end(create);
        let domain = b.build_phi(int, "domain")?;
        domain.add_incoming(&[
            (&self.constant(libc::AF_INET), v4),
            (&self.constant(libc::AF_INET6), v6),
        ]);
        let length = b.build_phi(int, "sockaddr_length")?;
        length.add_incoming(&[
            (&int.const_int(IPV4_SIZE, false), v4),
            (&int.const_int(IPV6_SIZE, false), v6),
        ]);
        Ok(Endpoint {
            storage,
            domain: domain.as_basic_value().into_int_value(),
            length: length.as_basic_value().into_int_value(),
            is_v6,
        })
    }

    /// `i64 koven.net.tcp_open(i64 high, i64 low, i64 family_port)`，或 NET2 的
    /// `i64 koven.net.udp_open(...)`：数据报 socket 不设 `SO_REUSEADDR`（两个都设该选项的 UDP socket
    /// 可绑定同一端点），也不 listen；其余步骤与失败清理相同。NET3 的 `koven.net.udp_connect(...)`
    /// 与 `udp_open` 相同，只把 bind 换成一次 connect（EINTR 也按失败关闭描述符，不重连）。
    fn define_open(
        &self,
        llvm: &LlvmModule<'ctx>,
        kind: SocketKind,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let datagram = kind != SocketKind::Listener;
        let function = self.function(
            llvm,
            match kind {
                SocketKind::Listener => "koven.net.tcp_open",
                SocketKind::Datagram => "koven.net.udp_open",
                SocketKind::ConnectedDatagram => "koven.net.udp_connect",
            },
            long.fn_type(&[long.into(), long.into(), long.into()], false),
        );
        let high = function.get_nth_param(0).expect("high").into_int_value();
        let low = function.get_nth_param(1).expect("low").into_int_value();
        let family_port = function
            .get_nth_param(2)
            .expect("family_port")
            .into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let Endpoint {
            storage,
            domain,
            length,
            is_v6,
        } = self.encode_endpoint(b, function, high, low, family_port)?;
        let flag = entry_alloca(b, int, "option_flag")?;
        b.build_store(flag, self.constant(1))?;
        let socket_failed = block("socket_failed");
        let created = block("created");
        let failed = block("failed_close");
        let v6only = block("v6only");
        let do_bind = block("bind");
        let listening = block("listening");

        let base_type = if datagram {
            libc::SOCK_DGRAM
        } else {
            libc::SOCK_STREAM
        };
        #[cfg(target_os = "linux")]
        let socket_type = base_type | libc::SOCK_CLOEXEC;
        #[cfg(target_os = "macos")]
        let socket_type = base_type;
        let descriptor = self.call(
            b,
            self.socket,
            &[
                domain.into(),
                self.constant(socket_type).into(),
                self.constant(0).into(),
            ],
            "descriptor",
        )?;
        let negative = b.build_int_compare(
            IntPredicate::SLT,
            descriptor,
            self.constant(0),
            "socket_error",
        )?;
        b.build_conditional_branch(negative, socket_failed, created)?;

        b.position_at_end(socket_failed);
        let status = self.status_from_errno(b)?;
        b.build_return(Some(&b.build_int_s_extend(status, long, "status")?))?;

        // 失败路径：先取 errno，再关闭描述符（close 可能改写 errno）。
        b.position_at_end(failed);
        let status = self.status_from_errno(b)?;
        self.call(b, self.close, &[descriptor.into()], "close_failed")?;
        b.build_return(Some(&b.build_int_s_extend(status, long, "status")?))?;

        b.position_at_end(created);
        #[cfg(target_os = "macos")]
        {
            let set = self.call(
                b,
                self.fcntl,
                &[
                    descriptor.into(),
                    self.constant(libc::F_SETFD).into(),
                    self.constant(libc::FD_CLOEXEC).into(),
                ],
                "cloexec",
            )?;
            let cloexec_ok = block("cloexec_ok");
            let error =
                b.build_int_compare(IntPredicate::SLT, set, self.constant(0), "fcntl_error")?;
            b.build_conditional_branch(error, failed, cloexec_ok)?;
            b.position_at_end(cloexec_ok);
            if datagram {
                // macOS 的 UDP 发送缓冲默认只有 `net.inet.udp.maxdgram`（通常 9216 字节），超出即 EMSGSIZE；
                // 抬到 65535，使 IPv4 上限 65507 字节的数据报与 Linux 一样能整报发出。
                let size = entry_alloca(b, int, "sndbuf_size")?;
                b.build_store(size, self.constant(65535))?;
                let sized = self.set_option(
                    b,
                    descriptor,
                    libc::SOL_SOCKET,
                    libc::SO_SNDBUF,
                    size,
                    "sndbuf",
                )?;
                let sndbuf_ok = block("sndbuf_ok");
                let error = b.build_int_compare(
                    IntPredicate::SLT,
                    sized,
                    self.constant(0),
                    "sndbuf_error",
                )?;
                b.build_conditional_branch(error, failed, sndbuf_ok)?;
                b.position_at_end(sndbuf_ok);
            }
        }
        if !datagram {
            let reuse = self.set_option(
                b,
                descriptor,
                libc::SOL_SOCKET,
                libc::SO_REUSEADDR,
                flag,
                "reuseaddr",
            )?;
            let reuse_ok = block("reuse_ok");
            let error =
                b.build_int_compare(IntPredicate::SLT, reuse, self.constant(0), "reuse_error")?;
            b.build_conditional_branch(error, failed, reuse_ok)?;
            b.position_at_end(reuse_ok);
        }
        b.build_conditional_branch(is_v6, v6only, do_bind)?;

        // IPv6 监听显式设为仅 IPv6，不依赖宿主默认。
        b.position_at_end(v6only);
        let only = self.set_option(
            b,
            descriptor,
            libc::IPPROTO_IPV6,
            libc::IPV6_V6ONLY,
            flag,
            "v6only",
        )?;
        let error =
            b.build_int_compare(IntPredicate::SLT, only, self.constant(0), "v6only_error")?;
        b.build_conditional_branch(error, failed, do_bind)?;

        b.position_at_end(do_bind);
        let attach = if kind == SocketKind::ConnectedDatagram {
            self.connect
        } else {
            self.bind
        };
        let bound = self.call(
            b,
            attach,
            &[descriptor.into(), storage.into(), length.into()],
            "bound",
        )?;
        let error =
            b.build_int_compare(IntPredicate::SLT, bound, self.constant(0), "bind_error")?;
        if datagram {
            // 数据报 socket 只 bind（或 connect），不 listen。
            b.build_conditional_branch(error, failed, listening)?;
        } else {
            let do_listen = block("listen");
            b.build_conditional_branch(error, failed, do_listen)?;
            b.position_at_end(do_listen);
            let listened = self.call(
                b,
                self.listen,
                &[descriptor.into(), self.constant(libc::SOMAXCONN).into()],
                "listened",
            )?;
            let error = b.build_int_compare(
                IntPredicate::SLT,
                listened,
                self.constant(0),
                "listen_error",
            )?;
            b.build_conditional_branch(error, failed, listening)?;
        }

        b.position_at_end(listening);
        if kind == SocketKind::Listener {
            // SPEC-1034：监听器非阻塞，accept 只在 poll 报告可读后调用；连接在其间被重置时 BSD 系的
            // accept 可能阻塞（候选稿 §5.1），非阻塞时改为 EAGAIN 并回到等待。
            self.set_nonblocking(b, function, descriptor, true, failed)?;
        }
        b.build_return(Some(&b.build_int_s_extend(descriptor, long, "fd")?))?;
        Ok(function)
    }

    /// `i32 koven.net.local_addr(i64 fd, ptr raw, i64 length)`：一次 getsockname，把完整本端地址
    /// 写入调用方独占的字节数组前缀并返回 0；失败返回负状态码。
    /// `name` 为 helper 名，`syscall` 为 getsockname 或 getpeername（NET1 的 `peer_addr`）。
    fn define_address_query(
        &self,
        llvm: &LlvmModule<'ctx>,
        name: &str,
        syscall: FunctionValue<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let pointer = self.context.ptr_type(AddressSpace::default());
        let function = self.function(
            llvm,
            name,
            int.fn_type(&[long.into(), pointer.into(), long.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let raw = function.get_nth_param(1).expect("raw").into_pointer_value();
        let length = function.get_nth_param(2).expect("length").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let query = block("query");
        let short = block("short");
        let failed = block("failed");
        let named = block("named");
        let unsupported = block("unsupported");

        // 数组不足 LOCAL_ADDR_SIZE 时不做系统调用、不写数组。
        b.position_at_end(entry);
        let too_short = b.build_int_compare(
            IntPredicate::SLT,
            length,
            long.const_int(LOCAL_ADDR_SIZE, false),
            "too_short",
        )?;
        b.build_conditional_branch(too_short, short, query)?;
        b.position_at_end(short);
        b.build_return(Some(&self.constant(INVALID_INPUT)))?;

        b.position_at_end(query);
        let storage = entry_alloca(b, self.storage, "sockaddr")?;
        b.build_store(storage, self.storage.const_zero())?;
        let size = entry_alloca(b, int, "sockaddr_length")?;
        b.build_store(size, int.const_int(STORAGE_SIZE as u64, false))?;
        let fd = b.build_int_truncate(descriptor, int, "fd")?;
        let result = self.call(
            b,
            syscall,
            &[fd.into(), storage.into(), size.into()],
            "named",
        )?;
        let error = b.build_int_compare(IntPredicate::SLT, result, self.constant(0), "error")?;
        b.build_conditional_branch(error, failed, named)?;

        b.position_at_end(failed);
        let status = self.status_from_errno(b)?;
        b.build_return(Some(&status))?;

        b.position_at_end(unsupported);
        b.build_return(Some(&self.constant(UNSUPPORTED)))?;

        b.position_at_end(named);
        self.emit_raw_address(b, function, storage, raw, self.constant(0), unsupported)?;
        Ok(function)
    }

    /// 从当前块起把 `storage` 中宿主给出的地址按 `netLocalAddr` 编码写入 `raw[0..23)` 并返回 `ok`：
    /// `raw[0]` 为 4 或 6，`raw[1..3]` 为网络序端口，`raw[3..19)` 为网络序地址（IPv4 只写前 4 字节），
    /// `raw[19..23)` 为网络序 scope id（IPv4 写 0）。地址族不是 IPv4/IPv6 时跳到 `unsupported`，不写数组。
    /// SPEC-1033：IPv6 的非零 scope id 如实写出，不再报 Unsupported；不检查是否为链路本地地址。
    /// 调用方已确认 `raw` 至少 23 字节。
    fn emit_raw_address(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        storage: PointerValue<'ctx>,
        raw: PointerValue<'ctx>,
        ok: IntValue<'ctx>,
        unsupported: inkwell::basic_block::BasicBlock<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let block = |name| self.context.append_basic_block(function, name);
        let v4 = block("ipv4");
        let not_v4 = block("not_v4");
        let v6 = block("ipv6");
        let family = self.load_family(b, storage)?;
        let is_v4 = b.build_int_compare(
            IntPredicate::EQ,
            family,
            self.constant(libc::AF_INET),
            "is_v4",
        )?;
        b.build_conditional_branch(is_v4, v4, not_v4)?;
        b.position_at_end(not_v4);
        let is_v6 = b.build_int_compare(
            IntPredicate::EQ,
            family,
            self.constant(libc::AF_INET6),
            "is_v6",
        )?;
        b.build_conditional_branch(is_v6, v6, unsupported)?;

        // raw[0] 为 4 或 6，raw[1..3] 为网络序端口，raw[3..] 为网络序地址，raw[19..23) 为网络序 scope；
        // sockaddr 的端口在偏移 2，IPv4 地址在偏移 4，IPv6 地址在偏移 8。
        let fill = |b: &Builder<'ctx>, version: u64, from: u64, bytes: u64, scope| {
            b.build_store(raw, self.byte.const_int(version, false))?;
            let port = self.byte_slot(b, raw, 1)?;
            b.build_memcpy(
                port,
                1,
                self.byte_slot(b, storage, 2)?,
                1,
                long.const_int(2, false),
            )?;
            let address = self.byte_slot(b, raw, 3)?;
            b.build_memcpy(
                address,
                1,
                self.byte_slot(b, storage, from)?,
                1,
                long.const_int(bytes, false),
            )?;
            self.store_big_endian(b, raw, ENDPOINT_SIZE, scope, 4)?;
            b.build_return(Some(&ok))?;
            Ok::<_, LlvmAdapterError>(())
        };

        b.position_at_end(v4);
        fill(b, 4, 4, 4, self.constant(0))?;

        // sockaddr_in6 的 scope id 在偏移 24，按宿主字节序存放。
        b.position_at_end(v6);
        let scope = b.build_load(int, self.byte_slot(b, storage, SCOPE_OFFSET)?, "scope")?;
        inkwell::values::BasicValue::as_instruction_value(&scope)
            .expect("load")
            .set_alignment(1)
            .map_err(|error| LlvmAdapterError::Build(error.to_string()))?;
        fill(b, 6, 8, 16, scope.into_int_value())
    }

    /// `i32 koven.net.close(i64 fd)`：恰好一次 close；失败按 errno 分类，不重试。
    fn define_close(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let function = self.function(llvm, "koven.net.close", int.fn_type(&[long.into()], false));
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let failed = block("failed");
        let closed = block("closed");
        b.position_at_end(entry);
        let fd = b.build_int_truncate(descriptor, int, "fd")?;
        let result = self.call(b, self.close, &[fd.into()], "closed")?;
        let error = b.build_int_compare(IntPredicate::SLT, result, self.constant(0), "error")?;
        b.build_conditional_branch(error, failed, closed)?;
        b.position_at_end(failed);
        let status = self.status_from_errno(b)?;
        b.build_return(Some(&status))?;
        b.position_at_end(closed);
        b.build_return(Some(&self.constant(0)))?;
        Ok(function)
    }
}
