use crate::package_component_match::{logical_path_segment_count, matches_package_component};

#[test]
fn package_component_and_count() {
    assert!(matches_package_component(true, true));
    assert!(!matches_package_component(false, true));
    assert!(!matches_package_component(true, false));
    assert_eq!(logical_path_segment_count(0), 1);
    assert_eq!(logical_path_segment_count(2), 3);
}
