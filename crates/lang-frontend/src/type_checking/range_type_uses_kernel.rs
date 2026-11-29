//! F6 Slice 57 共享纯内核：`type_checking/range_type_uses` 的 N1a 使用位置门禁与短路求值规则。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，先执行 O(1) 语法门禁再按需查询类型。

use crate::parser::{ParameterModeMarker, VariableKind};

/// 严格短路参数模式禁用门：仅当显式标注 `Own` 或 `Inout` 时，才检查参数类型是否包含 range carrier。
pub(crate) fn range_param_is_forbidden_by(
    mode_marker: Option<ParameterModeMarker>,
    has_range_ref: impl FnOnce() -> bool,
) -> bool {
    matches!(
        mode_marker,
        Some(ParameterModeMarker::Own(_) | ParameterModeMarker::Inout(_))
    ) && has_range_ref()
}

/// 严格短路局部变量门禁：仅当不是 `borrow val` 时，才按序检查显式类型标注与初始化表达式。
pub(crate) fn range_local_requires_borrow_val_by(
    kind: VariableKind,
    type_has_range: impl FnOnce() -> bool,
    init_has_range: impl FnOnce() -> bool,
) -> bool {
    !matches!(kind, VariableKind::BorrowVal(_)) && (type_has_range() || init_has_range())
}

/// 严格短路常量声明禁用门：显式类型标注命中 range carrier 时不再查询初始化表达式。
pub(crate) fn range_constant_is_forbidden_by(
    type_has_range: impl FnOnce() -> bool,
    init_has_range: impl FnOnce() -> bool,
) -> bool {
    type_has_range() || init_has_range()
}

/// 严格短路显式函数结果来源门禁：已声明 `result_source` 时不再检查返回类型是否含 range carrier。
pub(crate) fn range_explicit_result_missing_source_by(
    has_result_source: bool,
    return_type_has_range: impl FnOnce() -> bool,
) -> bool {
    !has_result_source && return_type_has_range()
}
