//! F6 Slice 61 共享纯内核：`ownership_checking/callable_provenance/graph` 的高度为 2 的平坦半格（`Bottom < Known(O) < Unknown`）与均匀输入折叠。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，严格保持短路求值。

use super::graph::NodeId;

/// 高度为 2 的平坦来源半格：`Bottom < Known(O) < Unknown`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OriginValue<O> {
    Bottom,
    Known(O),
    Unknown,
}

impl<O: Copy + Eq> OriginValue<O> {
    /// 平坦半格上确界（join）：满足交换律、结合律、幂等律，单调递增且秩不超过 2。
    #[inline]
    pub(crate) fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Bottom, value) | (value, Self::Bottom) => value,
            (Self::Known(left), Self::Known(right)) if left == right => self,
            _ => Self::Unknown,
        }
    }

    /// 叶子来源按有效性映射到平坦半格。
    #[inline]
    pub(crate) fn from_leaf(origin: O, is_valid: bool) -> Self {
        if is_valid {
            Self::Known(origin)
        } else {
            Self::Unknown
        }
    }

    /// 仅当求值结果唯一确定时提取来源，否则返回 `None`。
    #[inline]
    pub(crate) const fn into_known(self) -> Option<O> {
        match self {
            Self::Known(origin) => Some(origin),
            Self::Bottom | Self::Unknown => None,
        }
    }
}

/// 合并节点输入化简：空输入返回默认 `Unknown` 节点（`NodeId::default()`）；全部相同返回首项；首个不等处立即短路返回 `None`。
#[inline]
pub(crate) fn collapse_merge_inputs(inputs: &[NodeId]) -> Option<NodeId> {
    let Some(&first) = inputs.first() else {
        return Some(NodeId::default());
    };
    let mut index = 1;
    while index < inputs.len() {
        if inputs[index] != first {
            return None;
        }
        index += 1;
    }
    Some(first)
}
