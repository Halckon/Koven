//! SPEC-0927：`koven.net` 宿主原语在 SSA 中的操作数形态。
//!
//! `V` 是值（refine 阶段为 slot，SSA 为 `ValueId`）。地址字、端口编码与描述符是 Koven
//! `Long`/`Int` 标量；`NetHandle` 只由 `Adopt` 产出、由 `Close` 按值消费。`LocalAddr` 以 loan
//! 交付：token 共享借用、地址数组独占借用，调用结束即归还（SPEC-0927 §3）。SPEC-0992（NET2）追加
//! 数据报的 `UdpOpen`、`SendTo` 与带两个独占数组 loan 的 `ReceiveFrom`。SPEC-1032（NET3）追加不取
//! token 的 `Resolve`：主机名为 String 共享 loan，地址数组为独占 loan。

/// 一次网络原语调用；每种形态对应 `koven/net/net.ko` 的一个宿主原语。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NetCall<L, V> {
    /// `netTcpOpen(high, low, familyPort)`：socket、选项、bind、listen；返回描述符或负状态码，
    /// 失败时描述符已关闭。
    TcpOpen { high: V, low: V, family_port: V },
    /// `netAdopt(fd)`：把非负描述符包装为 `NetHandle`，不做系统调用。
    Adopt { descriptor: V },
    /// `netLocalAddr(handle, &raw)`：一次 getsockname，把完整本端地址写入 `raw` 前缀；返回 0
    /// 或负状态码。不保留任一 loan。
    LocalAddr { handle: L, raw: L },
    /// `netClose(own handle)`：消费句柄，宿主 close 一次，返回 0 或负状态码。
    Close { handle: V },
    /// NET1 `netTcpConnect(high, low, familyPort)`：socket、流选项、阻塞 connect；返回描述符或负
    /// 状态码，失败时描述符已关闭。
    TcpConnect { high: V, low: V, family_port: V },
    /// NET1 `netAccept(handle)`：共享借用监听 token，阻塞接受一个连接；返回新描述符或负状态码。
    /// 不保留 loan，新描述符不与监听 token 共享释放权。
    Accept { handle: L },
    /// NET1 `netRead(handle, &raw)`：共享借用流 token、独占借用字节数组，一次 recv 写入前缀；
    /// 返回字节数（0 为 EOF）或负状态码，失败时不写数组。
    Read { handle: L, raw: L },
    /// NET1 `netWrite(handle, bytes, offset)`：共享借用 token 与字节数组，一次 send 发送
    /// `offset` 起的后缀；返回正的字节数或负状态码。
    Write { handle: L, bytes: L, offset: V },
    /// NET1 `netShutdownWrite(handle)`：共享借用 token，只关写方向；返回 0 或负状态码。
    ShutdownWrite { handle: L },
    /// NET1 `netPeerAddr(handle, &raw)`：同 `LocalAddr`，读对端地址。
    PeerAddr { handle: L, raw: L },
    /// NET2 `netUdpOpen(high, low, familyPort)`：数据报 socket、选项、bind；返回描述符或负状态码，
    /// 失败时描述符已关闭。
    UdpOpen { high: V, low: V, family_port: V },
    /// NET2 `netSendTo(handle, bytes, high, low, familyPort)`：共享借用 token 与字节数组，把整个
    /// 数组作为一个数据报发往目标；返回发送计数或负状态码。
    SendTo {
        handle: L,
        bytes: L,
        high: V,
        low: V,
        family_port: V,
    },
    /// NET2 `netReceiveFrom(handle, &buffer, &raw)`：共享借用 token，独占借用调用方数组与地址
    /// 数组（两个互不别名的 loan）；取走一个数据报，返回写入计数或负状态码。
    ReceiveFrom { handle: L, buffer: L, raw: L },
    /// NET3 `netResolve(host, &raw)`：共享借用 String 主机名、独占借用地址数组，一次 getaddrinfo 把
    /// 去重后的地址逐条写入数组；返回条数或负状态码。不保留任一 loan。
    Resolve { host: L, raw: L },
}

impl<L: Copy, V: Copy> NetCall<L, V> {
    /// 逐个转换值操作数，保持形态不变。
    pub(crate) fn try_map<L2, V2, E>(
        self,
        mut loan: impl FnMut(L) -> Result<L2, E>,
        mut value: impl FnMut(V) -> Result<V2, E>,
    ) -> Result<NetCall<L2, V2>, E> {
        Ok(match self {
            Self::TcpOpen {
                high,
                low,
                family_port,
            } => NetCall::TcpOpen {
                high: value(high)?,
                low: value(low)?,
                family_port: value(family_port)?,
            },
            Self::Adopt { descriptor } => NetCall::Adopt {
                descriptor: value(descriptor)?,
            },
            Self::LocalAddr { handle, raw } => NetCall::LocalAddr {
                handle: loan(handle)?,
                raw: loan(raw)?,
            },
            Self::Close { handle } => NetCall::Close {
                handle: value(handle)?,
            },
            Self::TcpConnect {
                high,
                low,
                family_port,
            } => NetCall::TcpConnect {
                high: value(high)?,
                low: value(low)?,
                family_port: value(family_port)?,
            },
            Self::Accept { handle } => NetCall::Accept {
                handle: loan(handle)?,
            },
            Self::Read { handle, raw } => NetCall::Read {
                handle: loan(handle)?,
                raw: loan(raw)?,
            },
            Self::Write {
                handle,
                bytes,
                offset,
            } => NetCall::Write {
                handle: loan(handle)?,
                bytes: loan(bytes)?,
                offset: value(offset)?,
            },
            Self::ShutdownWrite { handle } => NetCall::ShutdownWrite {
                handle: loan(handle)?,
            },
            Self::PeerAddr { handle, raw } => NetCall::PeerAddr {
                handle: loan(handle)?,
                raw: loan(raw)?,
            },
            Self::UdpOpen {
                high,
                low,
                family_port,
            } => NetCall::UdpOpen {
                high: value(high)?,
                low: value(low)?,
                family_port: value(family_port)?,
            },
            Self::SendTo {
                handle,
                bytes,
                high,
                low,
                family_port,
            } => NetCall::SendTo {
                handle: loan(handle)?,
                bytes: loan(bytes)?,
                high: value(high)?,
                low: value(low)?,
                family_port: value(family_port)?,
            },
            Self::ReceiveFrom {
                handle,
                buffer,
                raw,
            } => NetCall::ReceiveFrom {
                handle: loan(handle)?,
                buffer: loan(buffer)?,
                raw: loan(raw)?,
            },
            Self::Resolve { host, raw } => NetCall::Resolve {
                host: loan(host)?,
                raw: loan(raw)?,
            },
        })
    }

    /// 被按值消费的 `NetHandle`（若有）。
    pub(crate) const fn consumed_handle(self) -> Option<V> {
        match self {
            Self::Close { handle } => Some(handle),
            _ => None,
        }
    }

    /// 值操作数，按源码实参顺序（含被消费的句柄）。
    pub(crate) fn values(self) -> Vec<V> {
        match self {
            Self::TcpOpen {
                high,
                low,
                family_port,
            }
            | Self::TcpConnect {
                high,
                low,
                family_port,
            }
            | Self::UdpOpen {
                high,
                low,
                family_port,
            }
            | Self::SendTo {
                high,
                low,
                family_port,
                ..
            } => vec![high, low, family_port],
            Self::Adopt { descriptor } => vec![descriptor],
            Self::Close { handle } => vec![handle],
            Self::Write { offset, .. } => vec![offset],
            Self::LocalAddr { .. }
            | Self::Accept { .. }
            | Self::Read { .. }
            | Self::ShutdownWrite { .. }
            | Self::PeerAddr { .. }
            | Self::ReceiveFrom { .. }
            | Self::Resolve { .. } => Vec::new(),
        }
    }

    /// 借用操作数（token 共享借用在前，字节数组借用在后：`Write`/`SendTo` 共享，其余独占；
    /// `ReceiveFrom` 先调用方数组、后地址数组；`Resolve` 先 String 主机名、后地址数组）。
    pub(crate) fn loans(self) -> Vec<L> {
        match self {
            Self::LocalAddr { handle, raw }
            | Self::Read { handle, raw }
            | Self::PeerAddr { handle, raw }
            | Self::Resolve { host: handle, raw } => vec![handle, raw],
            Self::Write { handle, bytes, .. } | Self::SendTo { handle, bytes, .. } => {
                vec![handle, bytes]
            }
            Self::ReceiveFrom {
                handle,
                buffer,
                raw,
            } => vec![handle, buffer, raw],
            Self::Accept { handle } | Self::ShutdownWrite { handle } => vec![handle],
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
impl<L, V> NetCall<L, V> {
    /// SSA 文本渲染的操作名（含尾随空格），实体随后按 loan、值的顺序渲染。
    pub(crate) const fn render_name(&self) -> &'static str {
        match self {
            Self::TcpOpen { .. } => "net.tcp_open ",
            Self::Adopt { .. } => "net.adopt ",
            Self::LocalAddr { .. } => "net.local_addr ",
            Self::Close { .. } => "net.close ",
            Self::TcpConnect { .. } => "net.tcp_connect ",
            Self::Accept { .. } => "net.accept ",
            Self::Read { .. } => "net.read ",
            Self::Write { .. } => "net.write ",
            Self::ShutdownWrite { .. } => "net.shutdown_write ",
            Self::PeerAddr { .. } => "net.peer_addr ",
            Self::UdpOpen { .. } => "net.udp_open ",
            Self::SendTo { .. } => "net.send_to ",
            Self::ReceiveFrom { .. } => "net.receive_from ",
            Self::Resolve { .. } => "net.resolve ",
        }
    }
}
