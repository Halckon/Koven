//! F6 Slice 62 共享纯内核：`type_checking/constant_evaluation` 的逻辑二元短路、负整数字面量直通与求值步进分流。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，严格保持短路求值。

use crate::parser::{BinaryOperator, PrefixOperator};

/// 常量求值步骤的纯分流结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StepEvalOutcome<V> {
    /// 上游操作数缺失（非确定常量），静默返回 `Ok(None)`，绝不调用求值闭包。
    MissingOperand,
    /// 操作数存在但常量运算溢出/除零/非法，转交 `evaluation_failure`。
    Failed,
    /// 求值成功并产生新常量值。
    Value(V),
}

/// 逻辑二元运算短路判定：仅当 `(Some(false), &&)` 或 `(Some(true), ||)` 时跳过右操作数。
#[inline]
pub(crate) const fn logical_binary_short_circuits(
    left_bool: Option<bool>,
    operator: BinaryOperator,
) -> bool {
    matches!(
        (left_bool, operator),
        (Some(false), BinaryOperator::LogicalAnd) | (Some(true), BinaryOperator::LogicalOr)
    )
}

/// 负整数字面量直通判定：仅当一元负号直接作用于整数字面量时跳过普通前缀步骤，避免正界溢出。
#[inline]
pub(crate) const fn should_fold_negative_integer_literal(
    operator: PrefixOperator,
    is_integer_literal: bool,
) -> bool {
    matches!(operator, PrefixOperator::Minus) && is_integer_literal
}

/// 严格短路求值步骤分流：当 `operand` 为 `None` 时绝不调用 `eval`，直接返回 `MissingOperand`。
#[inline]
pub(crate) fn classify_step_eval_by<T, V>(
    operand: Option<T>,
    eval: impl FnOnce(T) -> Option<V>,
) -> StepEvalOutcome<V> {
    let Some(operand) = operand else {
        return StepEvalOutcome::MissingOperand;
    };
    match eval(operand) {
        Some(value) => StepEvalOutcome::Value(value),
        None => StepEvalOutcome::Failed,
    }
}
