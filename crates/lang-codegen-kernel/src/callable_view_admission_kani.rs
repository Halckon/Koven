use crate::callable_view_admission::{
    CallableViewParamKind, CallableViewSlotKind, is_callable_view_param_allowed,
    is_callable_view_return_allowed, is_callable_view_slot_allowed,
};

fn any_param_kind() -> CallableViewParamKind {
    match kani::any::<u8>() % 4 {
        0 => CallableViewParamKind::SharedLoan,
        1 => CallableViewParamKind::ExclusiveLoan,
        2 => CallableViewParamKind::Value,
        _ => CallableViewParamKind::Place,
    }
}

fn any_slot_kind() -> CallableViewSlotKind {
    match kani::any::<u8>() % 10 {
        0 => CallableViewSlotKind::Return,
        1 => CallableViewSlotKind::AggregateField,
        2 => CallableViewSlotKind::TaggedUnionVariant,
        3 => CallableViewSlotKind::SequentialElement,
        4 => CallableViewSlotKind::MapKeyOrValue,
        5 => CallableViewSlotKind::NullableInner,
        6 => CallableViewSlotKind::HeapOwnerPayload,
        7 => CallableViewSlotKind::SharedOwnerPayload,
        8 => CallableViewSlotKind::OwnedClosureCapture,
        _ => CallableViewSlotKind::SharedClosureCapture,
    }
}

#[kani::proof]
fn verify_codegen_callable_view_param_only_shared_loan() {
    let kind = any_param_kind();
    assert_eq!(
        is_callable_view_param_allowed(kind),
        matches!(kind, CallableViewParamKind::SharedLoan)
    );
}

#[kani::proof]
fn verify_codegen_callable_view_return_always_rejected() {
    assert!(!is_callable_view_return_allowed());
}

#[kani::proof]
fn verify_codegen_callable_view_slot_only_shared_capture() {
    let slot = any_slot_kind();
    assert_eq!(
        is_callable_view_slot_allowed(slot),
        matches!(slot, CallableViewSlotKind::SharedClosureCapture)
    );
}
