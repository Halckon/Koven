//! 闭包捕获作用域、源码包含与跨线程传递能力聚合共享纯内核（零堆分配，供生产所有权检查器与 Kani 证明共用）。

use super::Transferability;

#[must_use]
pub(super) const fn combine_transferability(
    left: Transferability,
    right: Transferability,
) -> Transferability {
    match (left, right) {
        (Transferability::Error, _) | (_, Transferability::Error) => Transferability::Error,
        (Transferability::Unknown, _) | (_, Transferability::Unknown) => Transferability::Unknown,
        (Transferability::NotTransferable, _) | (_, Transferability::NotTransferable) => {
            Transferability::NotTransferable
        }
        (Transferability::Transferable, Transferability::Transferable) => {
            Transferability::Transferable
        }
    }
}

#[must_use]
pub(super) const fn span_bounds_contain(
    same_source: bool,
    outer_start: usize,
    outer_end: usize,
    inner_start: usize,
    inner_end: usize,
) -> bool {
    same_source && outer_start <= inner_start && inner_end <= outer_end
}

/// 在严格递减父链（`parent < id`）中判断 `target` 是否为 `start` 的祖先（含自身）。
#[must_use]
pub(super) fn scope_chain_contains(
    scope_count: usize,
    start: usize,
    target: usize,
    mut parent_of: impl FnMut(usize) -> Option<usize>,
) -> bool {
    let mut current = start;
    while current < scope_count {
        if current == target {
            return true;
        }
        let Some(parent) = parent_of(current) else {
            return false;
        };
        if parent >= current {
            return false;
        }
        current = parent;
    }
    false
}
