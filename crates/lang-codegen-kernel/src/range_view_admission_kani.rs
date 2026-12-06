use crate::range_view_admission::{
    RangeViewSlotKind, is_range_view_slot_forbidden, is_valid_range_source,
};

fn any_range_slot() -> RangeViewSlotKind {
    match kani::any::<u8>() % 8 {
        0 => RangeViewSlotKind::AggregateField,
        1 => RangeViewSlotKind::SequentialElement,
        2 => RangeViewSlotKind::MapKeyOrValue,
        3 => RangeViewSlotKind::SharedReferenceTarget,
        4 => RangeViewSlotKind::SharedOwnerPayload,
        5 => RangeViewSlotKind::ClosureCapture,
        6 => RangeViewSlotKind::CallableSignatureValueOrReturn,
        _ => RangeViewSlotKind::Other,
    }
}

#[kani::proof]
fn verify_codegen_range_view_slot_forbidden_iff() {
    let slot = any_range_slot();
    assert_eq!(
        is_range_view_slot_forbidden(slot),
        !matches!(slot, RangeViewSlotKind::Other)
    );
}

#[kani::proof]
fn verify_codegen_range_view_other_allowed() {
    assert!(!is_range_view_slot_forbidden(RangeViewSlotKind::Other));
}

#[kani::proof]
fn verify_codegen_range_source_iff_local_list() {
    let is_local_list: bool = kani::any();
    assert_eq!(is_valid_range_source(is_local_list), is_local_list);
}
