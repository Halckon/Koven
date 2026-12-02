//! F6 Slice 60 共享纯内核：`ownership_checking/cleanup_condition` 的多路决策 DAG 代数化简、分支边界与均匀折叠。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，严格保持短路求值。

use super::cleanup_condition::CleanupConditionId;

/// 返回合取（`conjunction = true`）或析取（`conjunction = false`）的 `(identity, absorbing)` 元。
#[inline]
pub(crate) const fn combine_bounds(conjunction: bool) -> (CleanupConditionId, CleanupConditionId) {
    if conjunction {
        (CleanupConditionId::ALWAYS, CleanupConditionId::NEVER)
    } else {
        (CleanupConditionId::NEVER, CleanupConditionId::ALWAYS)
    }
}

/// 纯布尔代数终端化简：命中吸收元、单位元或幂等项时直接返回化简结果，否则返回 `None` 交由 `Choice` 递归合并。
#[inline]
pub(crate) fn reduce_combine_terminal(
    left: CleanupConditionId,
    right: CleanupConditionId,
    conjunction: bool,
) -> Option<CleanupConditionId> {
    let (identity, absorbing) = combine_bounds(conjunction);
    if left == absorbing || right == absorbing {
        return Some(absorbing);
    }
    if left == identity || left == right {
        return Some(right);
    }
    if right == identity {
        return Some(left);
    }
    None
}

/// 若非空分支列表所有元素均等于首项，则折叠为该唯一条件；首个不相等处立即短路返回 `None`。
#[inline]
pub(crate) fn uniform_branch_target(branches: &[CleanupConditionId]) -> Option<CleanupConditionId> {
    let &first = branches.first()?;
    let mut index = 1;
    while index < branches.len() {
        if branches[index] != first {
            return None;
        }
        index += 1;
    }
    Some(first)
}

/// 校验分支选择下标是否落在 `[0, count)` 内。
#[inline]
pub(crate) const fn valid_branch_selection(selected: usize, count: usize) -> bool {
    selected < count
}

/// `when` 单条 alternative 比较结果的分支下标：`matched = true` 对应 0，`false` 对应 1。
#[inline]
pub(crate) const fn when_alternative_branch_index(matched: bool) -> usize {
    if matched { 0 } else { 1 }
}
