//! SPEC-0927：`koven.net` 宿主原语在 SSA 中的操作数形态。
//!
//! `V` 是值（refine 阶段为 slot，SSA 为 `ValueId`）。地址字、端口编码与描述符是 Koven
//! `Long`/`Int` 标量；`NetHandle` 只由 `Adopt` 产出、由 `Close` 按值消费。`LocalAddr` 以 loan
//! 交付：token 共享借用、地址数组独占借用，调用结束即归还（SPEC-0927 §3）。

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
            } => vec![high, low, family_port],
            Self::Adopt { descriptor } => vec![descriptor],
            Self::Close { handle } => vec![handle],
            Self::Write { offset, .. } => vec![offset],
            Self::LocalAddr { .. }
            | Self::Accept { .. }
            | Self::Read { .. }
            | Self::ShutdownWrite { .. }
            | Self::PeerAddr { .. } => Vec::new(),
        }
    }

    /// 借用操作数（token 共享借用在前，字节数组借用在后：`Write` 共享，其余独占）。
    pub(crate) fn loans(self) -> Vec<L> {
        match self {
            Self::LocalAddr { handle, raw }
            | Self::Read { handle, raw }
            | Self::PeerAddr { handle, raw } => vec![handle, raw],
            Self::Write { handle, bytes, .. } => vec![handle, bytes],
            Self::Accept { handle } | Self::ShutdownWrite { handle } => vec![handle],
            _ => Vec::new(),
        }
    }
}
