use crate::selector_segments_guard::is_valid_selector_shape;

#[kani::proof]
fn verify_cli_selector_zero_segments_rejected_exhaustive() {
    let all_valid: bool = kani::any();
    assert!(!is_valid_selector_shape(0, all_valid));
}

#[kani::proof]
fn verify_cli_selector_invalid_segment_rejected_full_usize() {
    let count: usize = kani::any();
    assert!(!is_valid_selector_shape(count, false));
}

#[kani::proof]
fn verify_cli_selector_valid_iff_full_usize() {
    let count: usize = kani::any();
    let all_valid: bool = kani::any();
    assert!(is_valid_selector_shape(count, all_valid) == (count >= 1 && all_valid));
}
