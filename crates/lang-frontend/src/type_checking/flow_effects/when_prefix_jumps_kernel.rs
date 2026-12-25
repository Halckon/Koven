//! F6 第四十七片：`type_checking/flow_effects`（`when_prefix` 与 `syntactic_jumps`）零分配共享纯内核。
//!
//! 将 `when` 条件前缀扫描的单步状态转移、`when` 条件抽象布尔结果选取、`if`/`when`/序列的
//! 语法必停（控制转移）传播，以及调用 callee 的无条件求值范围判定抽离为纯函数，由生产代码与
//! Kani harness 直接共享。

/// `when` 条件前缀扫描单步结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WhenConditionStepResult {
    pub(crate) may_match: bool,
    pub(crate) terminates_when: bool,
}

/// `syntactic_jumps` 看到的调用 callee 形态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CallCalleeShape {
    NameOrSuper,
    DirectMember,
    SafeMember,
    Other,
}

/// 调用表达式无条件求值的子表达式范围。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CallEvalScope {
    ArgumentsOnly,
    ReceiverAndArguments,
    ReceiverOnly,
    CalleeAndArguments,
}

/// 选取单个 `when` 条件的抽象布尔结果：仅无 subject 的表达式条件使用 `expr_outcome`，
/// 其余一律保守为 `(true, true)`。
#[inline]
pub(crate) const fn when_condition_outcome(
    subjectful: bool,
    is_expression_condition: bool,
    expr_outcome: (bool, bool),
) -> (bool, bool) {
    if !subjectful && is_expression_condition {
        expr_outcome
    } else {
        (true, true)
    }
}

/// `visit_when_prefix` 对单条条件执行一步状态转移。
///
/// 若 `operand_stops` 为 `true`，则在条件求值阶段即控制转移：`may_match` 保持不变并终止整个 `when`；
/// 否则更新 `may_match |= yes`，且当 `!no` 时该分支必然命中并终止后续分支。
#[inline]
pub(crate) const fn when_condition_step(
    may_match: bool,
    operand_stops: bool,
    (yes, no): (bool, bool),
) -> WhenConditionStepResult {
    if operand_stops {
        WhenConditionStepResult {
            may_match,
            terminates_when: true,
        }
    } else {
        WhenConditionStepResult {
            may_match: may_match || yes,
            terminates_when: !no,
        }
    }
}

/// `if` 表达式的语法必停规则：条件必停，或 `then` 与 `else` 均存在且均必停。
#[inline]
pub(crate) const fn if_stops(
    condition_stops: bool,
    then_stops: bool,
    else_stops: Option<bool>,
) -> bool {
    condition_stops || (then_stops && matches!(else_stops, Some(true)))
}

/// `when` 表达式的语法必停规则：subject 必停，或所有分支均不可漏过且无任一分支体可正常完成。
#[inline]
pub(crate) const fn when_stops(
    subject_stops: bool,
    may_miss: bool,
    may_complete_entry: bool,
) -> bool {
    subject_stops || (!may_miss && !may_complete_entry)
}

/// 顺序求值节点序列的语法必停规则：按序短路求值，遇首个必停子节点即刻返回 `true`（零堆分配）。
#[inline]
pub(crate) fn sequence_stops_by<T>(items: &[T], mut item_stops: impl FnMut(&T) -> bool) -> bool {
    let mut index = 0;
    while index < items.len() {
        if item_stops(&items[index]) {
            return true;
        }
        index += 1;
    }
    false
}

/// 判定调用表达式 callee 形态对应的无条件求值范围（`?.` 安全成员调用仅无条件求值 receiver；
/// 分组、下标、调用结果等其他 callee 先求值 callee 自身，再求值全部实参）。
#[inline]
pub(crate) const fn call_callee_eval_scope(shape: CallCalleeShape) -> CallEvalScope {
    match shape {
        CallCalleeShape::NameOrSuper => CallEvalScope::ArgumentsOnly,
        CallCalleeShape::DirectMember => CallEvalScope::ReceiverAndArguments,
        CallCalleeShape::SafeMember => CallEvalScope::ReceiverOnly,
        CallCalleeShape::Other => CallEvalScope::CalleeAndArguments,
    }
}
