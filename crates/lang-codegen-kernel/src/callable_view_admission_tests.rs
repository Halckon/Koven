use crate::callable_view_admission::{
    CallableViewParamKind, CallableViewSlotKind, is_callable_view_param_allowed,
    is_callable_view_return_allowed, is_callable_view_slot_allowed,
};

#[test]
fn callable_view_param_rules() {
    assert!(is_callable_view_param_allowed(
        CallableViewParamKind::SharedLoan
    ));
    assert!(!is_callable_view_param_allowed(
        CallableViewParamKind::ExclusiveLoan
    ));
    assert!(!is_callable_view_param_allowed(
        CallableViewParamKind::Value
    ));
    assert!(!is_callable_view_param_allowed(
        CallableViewParamKind::Place
    ));
    assert!(!is_callable_view_return_allowed());
}

#[test]
fn callable_view_slot_rules() {
    assert!(is_callable_view_slot_allowed(
        CallableViewSlotKind::SharedClosureCapture
    ));
    for slot in [
        CallableViewSlotKind::Return,
        CallableViewSlotKind::AggregateField,
        CallableViewSlotKind::TaggedUnionVariant,
        CallableViewSlotKind::SequentialElement,
        CallableViewSlotKind::MapKeyOrValue,
        CallableViewSlotKind::NullableInner,
        CallableViewSlotKind::HeapOwnerPayload,
        CallableViewSlotKind::SharedOwnerPayload,
        CallableViewSlotKind::OwnedClosureCapture,
    ] {
        assert!(!is_callable_view_slot_allowed(slot));
    }
}
