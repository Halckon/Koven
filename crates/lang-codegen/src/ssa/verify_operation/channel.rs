//! SPEC-0919：channel 操作的类型合同（ADR-0045 切片 3）。

use super::{entity_type, is_boolean, single_value_result, value_type};
use crate::ssa::model::{
    ChannelEnd, EntityId, EntityType, Function, Module, SsaTypeId, SsaTypeKind, ValueId,
};

/// 端点操作数（值或共享借用）的元素类型；端点侧必须与 `end` 一致。
fn endpoint_element(
    module: &Module,
    function: &Function,
    endpoint: EntityId,
    end: ChannelEnd,
) -> Option<SsaTypeId> {
    let ty = match entity_type(function, endpoint) {
        EntityType::Value(ty) | EntityType::Loan { target: ty, .. } => ty,
        EntityType::Place(_) => return None,
    };
    match module.type_kind(ty)? {
        SsaTypeKind::ChannelEndpoint {
            element,
            end: actual,
        } if *actual == end => Some(*element),
        _ => None,
    }
}

/// 结果是 `Channel<T>` 聚合 `{Sender<T>, Receiver<T>}`。
pub(super) fn channel_open_contract(
    module: &Module,
    channel: SsaTypeId,
    results: &[EntityType],
) -> bool {
    let Some([sender, receiver]) = module.aggregate_fields(channel) else {
        return false;
    };
    let (
        Some(SsaTypeKind::ChannelEndpoint {
            element: sent,
            end: ChannelEnd::Sender,
        }),
        Some(SsaTypeKind::ChannelEndpoint {
            element: received,
            end: ChannelEnd::Receiver,
        }),
    ) = (module.type_kind(*sender), module.type_kind(*receiver))
    else {
        return false;
    };
    sent == received && single_value_result(results) == Some(channel)
}

/// 借用发送端，按值移入元素，结果为 Boolean。
pub(super) fn channel_send_contract(
    module: &Module,
    function: &Function,
    sender: EntityId,
    value: ValueId,
    results: &[EntityType],
) -> bool {
    endpoint_element(module, function, sender, ChannelEnd::Sender).is_some()
        && endpoint_element(module, function, sender, ChannelEnd::Sender)
            == value_type(function, value)
        && single_value_result(results).is_some_and(|ty| is_boolean(module, ty))
}

/// 借用发送端，结果是同元素类型的新发送端。
pub(super) fn sender_clone_contract(
    module: &Module,
    function: &Function,
    sender: EntityId,
    results: &[EntityType],
) -> bool {
    let Some(element) = endpoint_element(module, function, sender, ChannelEnd::Sender) else {
        return false;
    };
    single_value_result(results).is_some_and(|ty| {
        module.type_kind(ty)
            == Some(&SsaTypeKind::ChannelEndpoint {
                element,
                end: ChannelEnd::Sender,
            })
    })
}

/// 借用接收端，结果是元素类型的可空值；元素本身已可空时结果扁平化为同一可空类型。
pub(super) fn channel_receive_contract(
    module: &Module,
    function: &Function,
    receiver: EntityId,
    results: &[EntityType],
) -> bool {
    let Some(element) = endpoint_element(module, function, receiver, ChannelEnd::Receiver) else {
        return false;
    };
    single_value_result(results).is_some_and(|ty| {
        if module.nullable_inner(element).is_some() {
            ty == element
        } else {
            module.nullable_inner(ty) == Some(element)
        }
    })
}
