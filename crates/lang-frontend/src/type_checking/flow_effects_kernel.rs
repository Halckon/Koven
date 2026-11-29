//! F6 第四十五片：`type_checking/flow_effects` 零分配共享纯内核。
//!
//! 将布尔抽象结果代数（字面量、逻辑非、短路与/或）、右操作数旁路判定、反向布尔边需求传播
//! 与旁路流版本可恢复性守卫抽离为纯函数，由生产 `flow_effects.rs` / `result_edges.rs` 与
//! Kani harness 直接共享。

/// 布尔字面量对应的 `(can_be_true, can_be_false)` 抽象结果。
#[inline]
pub(crate) const fn boolean_literal_outcomes(value: bool) -> (bool, bool) {
    (value, !value)
}

/// 逻辑非对 `(can_be_true, can_be_false)` 的抽象变换。
#[inline]
pub(crate) const fn negate_outcomes((yes, no): (bool, bool)) -> (bool, bool) {
    (no, yes)
}

/// 短路逻辑与 `left && right` 的抽象布尔结果。
#[inline]
pub(crate) const fn logical_and_outcomes(
    (yes, no): (bool, bool),
    (rhs_yes, rhs_no): (bool, bool),
) -> (bool, bool) {
    (yes && rhs_yes, no || (yes && rhs_no))
}

/// 短路逻辑或 `left || right` 的抽象布尔结果。
#[inline]
pub(crate) const fn logical_or_outcomes(
    (yes, no): (bool, bool),
    (rhs_yes, rhs_no): (bool, bool),
) -> (bool, bool) {
    (yes || (no && rhs_yes), no && rhs_no)
}

/// 判定短路逻辑运算符（`is_and == true` 为 `&&`，`false` 为 `||`）是否必然旁路右操作数。
#[inline]
pub(crate) const fn rhs_is_bypassed((yes, no): (bool, bool), is_and: bool) -> bool {
    if is_and { !yes } else { !no }
}

/// 短路逻辑与 `left && right` 在目标结果边 `(want_true, want_false)` 下向左右子表达式传播的需求。
/// 返回 `((left_want_true, left_want_false), (right_want_true, right_want_false))`。
#[inline]
pub(crate) const fn logical_and_child_demands(
    (want_true, want_false): (bool, bool),
    left_true: bool,
    (right_true, right_false): (bool, bool),
) -> ((bool, bool), (bool, bool)) {
    let left_demand = (
        (want_true && right_true) || (want_false && right_false),
        want_false,
    );
    let right_demand = (
        left_true && want_true && right_true,
        left_true && want_false && right_false,
    );
    (left_demand, right_demand)
}

/// 短路逻辑或 `left || right` 在目标结果边 `(want_true, want_false)` 下向左右子表达式传播的需求。
/// 返回 `((left_want_true, left_want_false), (right_want_true, right_want_false))`。
#[inline]
pub(crate) const fn logical_or_child_demands(
    (want_true, want_false): (bool, bool),
    left_false: bool,
    (right_true, right_false): (bool, bool),
) -> ((bool, bool), (bool, bool)) {
    let left_demand = (
        want_true,
        (want_true && right_true) || (want_false && right_false),
    );
    let right_demand = (
        left_false && want_true && right_true,
        left_false && want_false && right_false,
    );
    (left_demand, right_demand)
}

/// 判定被旁路写入的流版本号是否可安全回滚到进入前的版本（排除 `u64::MAX` 饱和态且要求版本严格递增）。
#[inline]
pub(crate) const fn can_restore_bypassed_version(
    previous: Option<u64>,
    current: Option<u64>,
) -> bool {
    let prev = match previous {
        Some(v) => v,
        None => 0,
    };
    let curr = match current {
        Some(v) => v,
        None => 0,
    };
    curr != u64::MAX && prev < curr
}
