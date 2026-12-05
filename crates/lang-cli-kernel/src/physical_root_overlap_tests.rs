use crate::physical_root_overlap::physical_roots_overlap;

#[test]
fn physical_overlap_is_symmetric() {
    assert!(!physical_roots_overlap(false, false));
    assert!(physical_roots_overlap(true, false));
    assert!(physical_roots_overlap(false, true));
    assert!(physical_roots_overlap(true, true));
}
