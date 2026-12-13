//! SPEC-0927：`koven.net` 宿主原语在 SSA 中的操作数形态。
//!
//! `V` 是值（refine 阶段为 slot，SSA 为 `ValueId`）。地址字、端口编码与描述符是 Koven
//! `Long`/`Int` 标量；`NetHandle` 只由 `Adopt` 产出、由 `Close` 按值消费。`LocalAddr` 读取
//! owner 私有的只读描述符副本，不借用 token（C8 落地后改回借用，见 SPEC-0927 §3）。

/// 一次网络原语调用；每种形态对应 `koven/net/net.ko` 的一个宿主原语。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NetCall<V> {
    /// `netTcpOpen(high, low, familyPort)`：socket、选项、bind、listen；返回描述符或负状态码，
    /// 失败时描述符已关闭。
    TcpOpen { high: V, low: V, family_port: V },
    /// `netAdopt(fd)`：把非负描述符包装为 `NetHandle`，不做系统调用。
    Adopt { descriptor: V },
    /// `netLocalAddr(fd, part)`：part 0 为 `family<<16 | port` 或负状态码，1 与 2 为地址高低字。
    LocalAddr { descriptor: V, part: V },
    /// `netClose(own handle)`：消费句柄，宿主 close 一次，返回 0 或负状态码。
    Close { handle: V },
}

impl<V: Copy> NetCall<V> {
    /// 逐个转换值操作数，保持形态不变。
    pub(crate) fn try_map<V2, E>(
        self,
        mut value: impl FnMut(V) -> Result<V2, E>,
    ) -> Result<NetCall<V2>, E> {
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
            Self::LocalAddr { descriptor, part } => NetCall::LocalAddr {
                descriptor: value(descriptor)?,
                part: value(part)?,
            },
            Self::Close { handle } => NetCall::Close {
                handle: value(handle)?,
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
            } => vec![high, low, family_port],
            Self::Adopt { descriptor } => vec![descriptor],
            Self::LocalAddr { descriptor, part } => vec![descriptor, part],
            Self::Close { handle } => vec![handle],
        }
    }
}
