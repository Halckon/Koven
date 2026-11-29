//! F6 第四十四片：`type_checking/source_authority`、`rc` 与 `string` 零分配共享纯内核。
//!
//! 将宿主来源能力查询、幂等授权与快照推进同步决策，以及 `Rc<T>` / `String::clone` 的内建
//! 参数/结果所有权模式映射抽离为纯函数，由生产代码与 Kani harness 直接共享。

use super::{ParameterMode, RcOperationKind, StringOperationKind};

/// 宿主来源授权的单步决策：插入新来源与推进环境快照严格同步。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SourceGrantDecision {
    pub(crate) should_insert: bool,
    pub(crate) should_advance_snapshot: bool,
}

/// 在已授权来源切片中执行无堆分配成员查询。
#[inline]
pub(crate) fn is_source_authorized<T: PartialEq>(authorized: &[T], candidate: &T) -> bool {
    let mut index = 0;
    while index < authorized.len() {
        if authorized[index] == *candidate {
            return true;
        }
        index += 1;
    }
    false
}

/// 根据来源是否已授权，决定是否插入并推进环境快照。
#[inline]
pub(crate) const fn decide_source_grant(already_authorized: bool) -> SourceGrantDecision {
    let is_new = !already_authorized;
    SourceGrantDecision {
        should_insert: is_new,
        should_advance_snapshot: is_new,
    }
}

/// 映射 `Rc<T>` 内建操作结果的所有权模式（`.share()` 产出 `Value`，`.value` 产出 `Borrow`）。
#[inline]
pub(crate) const fn rc_result_mode(kind: RcOperationKind) -> ParameterMode {
    match kind {
        RcOperationKind::Share => ParameterMode::Value,
        RcOperationKind::Value => ParameterMode::Borrow,
    }
}

/// 映射 `String` 内建操作的 receiver 所有权模式（`Clone` 为 `Borrow`）。
#[inline]
pub(crate) const fn string_operation_receiver_mode(kind: StringOperationKind) -> ParameterMode {
    match kind {
        StringOperationKind::Clone => ParameterMode::Borrow,
    }
}

/// 映射 `String` 内建操作的结果所有权模式（`Clone` 为 `Value`）。
#[inline]
pub(crate) const fn string_operation_result_mode(kind: StringOperationKind) -> ParameterMode {
    match kind {
        StringOperationKind::Clone => ParameterMode::Value,
    }
}
