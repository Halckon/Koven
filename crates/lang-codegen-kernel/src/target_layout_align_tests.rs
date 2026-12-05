use super::target_layout_align::{
    LayoutStepFailure, align_up_u128, step_record_field, unsigned_max_u128,
};

#[test]
fn align_up_and_unsigned_max_examples() {
    assert_eq!(align_up_u128(0, 0), None);
    assert_eq!(align_up_u128(5, 4), Some(8));
    assert_eq!(align_up_u128(8, 4), Some(8));
    assert_eq!(unsigned_max_u128(0), 0);
    assert_eq!(unsigned_max_u128(8), 255);
    assert_eq!(unsigned_max_u128(64), u128::from(u64::MAX));
    assert_eq!(unsigned_max_u128(128), u128::MAX);
}

#[test]
fn step_record_field_checks_alignment_and_bounds() {
    assert_eq!(
        step_record_field(0, 1, 4, 0, 100),
        Err(LayoutStepFailure::ZeroAlignment)
    );
    assert_eq!(step_record_field(1, 1, 4, 4, 100), Ok((8, 4)));
    assert_eq!(
        step_record_field(1, 1, 10, 4, 10),
        Err(LayoutStepFailure::ExceedsTarget {
            value: 14,
            maximum: 10
        })
    );
}
