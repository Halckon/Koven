//! F6 第四十八片：`type_checking/result_source` 与 `declaration_frontier` 零分配共享纯内核。
//!
//! 将 carrier 结果的 receiver/参数模式准入、carrier 元素类型形态一致性检查，以及声明前沿
//! （扩展接收者优先于未授权 carrier producer）的语义门分类抽离为纯函数，由生产代码与
//! Kani harness 直接共享。

use super::ParameterMode;

/// carrier 来源参数的模式分类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CarrierParamModeKind {
    DefaultOrBorrow,
    OwnOrInout,
}

/// `declaration_frontier::unsupported_declaration` 的语义门分类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DeclarationFrontierRejection {
    Allowed,
    ExtensionReceiver,
    UnauthorizedCarrierProducer,
}

/// 判定 receiver 模式是否满足 carrier 结果来源要求（仅 `Some(ParameterMode::Borrow)` 允许）。
#[inline]
pub(crate) const fn carrier_receiver_allowed(receiver: Option<ParameterMode>) -> bool {
    matches!(receiver, Some(ParameterMode::Borrow))
}

/// 判定参数模式标记是否满足 carrier 结果来源要求（仅默认或 Borrow 允许，Own/Inout 拒绝）。
#[inline]
pub(crate) const fn carrier_param_mode_allowed(kind: CarrierParamModeKind) -> bool {
    matches!(kind, CarrierParamModeKind::DefaultOrBorrow)
}

/// 判定 carrier 结果与来源的元素类型是否满足形态合同：
/// 非 carrier 合同恒有效；carrier 合同要求结果元素存在且与来源元素严格相等。
#[inline]
pub(crate) fn carrier_shape_valid<T: Eq>(
    is_carrier: bool,
    result_element: &Option<T>,
    source_element: &Option<T>,
) -> bool {
    !is_carrier || (result_element.is_some() && result_element == source_element)
}

/// 判定声明前沿语义门结果：
/// 非函数恒放行；函数中扩展接收者拒绝严格优先于未授权显式 carrier producer 拒绝。
#[inline]
pub(crate) const fn classify_declaration_frontier(
    is_function: bool,
    has_extension_receiver: bool,
    is_explicit_carrier: bool,
    authorized_producer: bool,
) -> DeclarationFrontierRejection {
    if !is_function {
        return DeclarationFrontierRejection::Allowed;
    }
    if has_extension_receiver {
        return DeclarationFrontierRejection::ExtensionReceiver;
    }
    if !authorized_producer && is_explicit_carrier {
        return DeclarationFrontierRejection::UnauthorizedCarrierProducer;
    }
    DeclarationFrontierRejection::Allowed
}
