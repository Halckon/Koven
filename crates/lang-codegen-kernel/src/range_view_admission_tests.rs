use crate::range_view_admission::{
    RangeViewSlotKind, is_range_view_slot_forbidden, is_valid_range_source,
};

#[test]
fn range_view_admission_rules() {
    assert!(!is_range_view_slot_forbidden(RangeViewSlotKind::Other));
    for slot in [
        RangeViewSlotKind::AggregateField,
        RangeViewSlotKind::SequentialElement,
        RangeViewSlotKind::MapKeyOrValue,
        RangeViewSlotKind::SharedReferenceTarget,
        RangeViewSlotKind::SharedOwnerPayload,
        RangeViewSlotKind::ClosureCapture,
        RangeViewSlotKind::CallableSignatureValueOrReturn,
    ] {
        assert!(is_range_view_slot_forbidden(slot));
    }
    assert!(is_valid_range_source(true));
    assert!(!is_valid_range_source(false));
}
