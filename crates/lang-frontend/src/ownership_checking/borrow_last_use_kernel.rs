//! F6 Slice 52 共享纯内核：`ownership_checking/borrow_last_use` 借用存活闭包、父链扩展门与直线表达式过滤。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；保留 `BTreeSet::intersection` 与 `BTreeSet::difference`
//! 原有序集合算法（不退化为逐项 `contains` 查找）与短路父链插入。

use std::collections::BTreeSet;

use crate::parser::BinaryOperator;

/// 判断父绑定是否应加入待扩展队列：先检查是否属于 `active`，仅当属于时才执行 `insert_live`。
pub(crate) fn should_propagate_parent_live_by(
    parent_in_active: impl FnOnce() -> bool,
    insert_live: impl FnOnce() -> bool,
) -> bool {
    parent_in_active() && insert_live()
}

/// 使用有序集合交集与差集计算父链闭合后的死绑定集合，保持与原始 `BTreeSet` 实现相同的键比较复杂度。
pub(crate) fn compute_dead_bindings<S: Copy + Ord>(
    active: &BTreeSet<S>,
    inherited: &BTreeSet<S>,
    future: &BTreeSet<S>,
    mut parent: impl FnMut(S) -> Option<S>,
) -> BTreeSet<S> {
    let mut live = active
        .intersection(future)
        .copied()
        .collect::<BTreeSet<_>>();
    live.extend(active.intersection(inherited));
    let mut pending = live.iter().copied().collect::<Vec<_>>();
    while let Some(binding) = pending.pop() {
        if let Some(parent) = parent(binding)
            && should_propagate_parent_live_by(|| active.contains(&parent), || live.insert(parent))
        {
            pending.push(parent);
        }
    }
    active.difference(&live).copied().collect()
}

/// 判断二元运算符是否属于直线借用分析支持的无短路/无条件求值运算符。
pub(crate) const fn is_supported_straight_line_binary_op(operator: BinaryOperator) -> bool {
    !matches!(
        operator,
        BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr | BinaryOperator::Elvis
    )
}

/// 判断在带可选命名范围循环过滤时，是否应记录当前语句之后的未来使用集合。
pub(crate) fn should_record_after_statement<T: PartialEq>(
    named_loop_last_read: Option<T>,
    statement: T,
) -> bool {
    named_loop_last_read.is_none_or(|last_read| statement == last_read)
}
