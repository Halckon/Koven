use super::rename_kernel::{edit_span_valid, shift_offset, span_slice_in_bounds};

#[test]
fn shift_offset_handles_before_inside_after_and_equal_length() {
    let edits = [(4, 7), (12, 15)];
    assert_eq!(shift_offset(2, &edits, 5), 2);
    assert_eq!(shift_offset(5, &edits, 5), 9);
    assert_eq!(shift_offset(10, &edits, 5), 12);
    assert_eq!(shift_offset(13, &edits, 5), 19);
    assert_eq!(shift_offset(20, &edits, 5), 24);
    assert_eq!(shift_offset(20, &edits, 3), 20);
}

#[test]
fn edit_span_valid_and_slice_bounds_reject_overlap_and_oob() {
    assert!(edit_span_valid(0, 2, 5, 10));
    assert!(!edit_span_valid(3, 2, 5, 10));
    assert!(!edit_span_valid(0, 6, 5, 10));
    assert!(!edit_span_valid(0, 2, 11, 10));
    assert!(span_slice_in_bounds(2, 5, 10));
    assert!(!span_slice_in_bounds(6, 5, 10));
}
