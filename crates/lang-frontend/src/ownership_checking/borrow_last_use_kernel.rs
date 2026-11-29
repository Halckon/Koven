//! F6 Slice 52 共享纯内核：`ownership_checking/borrow_last_use` 借用存活闭包、死绑定分类与直线表达式过滤。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，不改变任何既有行为。

use crate::parser::BinaryOperator;

/// 判断绑定是否作为初始存活种子进入父链闭包（必须属于 active，且出现在 future 或 inherited）。
pub(crate) const fn seed_is_live(in_active: bool, in_future: bool, in_inherited: bool) -> bool {
    in_active && (in_future || in_inherited)
}

/// 判断父绑定是否应加入待扩展队列（仅当属于 active 且尚未标记为存活）。
pub(crate) const fn should_propagate_parent_live(
    parent_in_active: bool,
    parent_already_live: bool,
) -> bool {
    parent_in_active && !parent_already_live
}

/// 判断绑定在父链存活闭包完成后是否可判定为死绑定。
pub(crate) const fn is_dead_after_closure(in_active: bool, in_live: bool) -> bool {
    in_active && !in_live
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
