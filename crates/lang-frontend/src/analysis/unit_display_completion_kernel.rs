//! F6 Slice 56 共享纯内核：`analysis/unit_display_completion` 隐式 Display 补全的身份门、资格门与显式调用派发过滤。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，严格保持短路求值。

/// 严格短路身份门：仅当 `typed` 与原始输入兼容时，才检查 `owned` 是否匹配 `typed`。
pub(crate) fn display_completion_identity_valid_by(
    typed_compatible: impl FnOnce() -> bool,
    owned_matches_raw: impl FnOnce() -> bool,
) -> bool {
    typed_compatible() && owned_matches_raw()
}

/// 严格短路资格门：要求类型事实有效、无所有权诊断、无 deferred，且具备基础类型能力或常量控制事实。
pub(crate) fn display_completion_eligible_by(
    valid_type_facts: impl FnOnce() -> bool,
    diagnostics_empty: impl FnOnce() -> bool,
    deferred_empty: impl FnOnce() -> bool,
    valid_basic_types: impl FnOnce() -> bool,
    has_constant_control: impl FnOnce() -> bool,
) -> bool {
    valid_type_facts()
        && diagnostics_empty()
        && deferred_empty()
        && (valid_basic_types() || has_constant_control())
}

/// 严格短路显式调用过滤门：未进入的调用点绝不查询 `may_dispatch`；进入且未明确拒绝（`!= Some(false)`）时保留。
pub(crate) fn should_include_explicit_call_by(
    was_entered: bool,
    may_dispatch: impl FnOnce() -> Option<bool>,
) -> bool {
    was_entered && may_dispatch() != Some(false)
}
