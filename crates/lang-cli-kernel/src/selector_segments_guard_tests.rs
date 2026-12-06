use crate::selector_segments_guard::is_valid_selector_shape;

#[test]
fn selector_shape_requires_nonempty_and_all_valid() {
    assert!(!is_valid_selector_shape(0, true));
    assert!(!is_valid_selector_shape(1, false));
    assert!(!is_valid_selector_shape(3, false));
    assert!(is_valid_selector_shape(1, true));
    assert!(is_valid_selector_shape(3, true));
}
