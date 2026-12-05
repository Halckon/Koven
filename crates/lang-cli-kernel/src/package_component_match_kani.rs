use crate::package_component_match::{logical_path_segment_count, matches_package_component};

#[kani::proof]
fn verify_cli_pkg_component_match_iff_exhaustive() {
    let is_normal: bool = kani::any();
    let eq_seg: bool = kani::any();
    assert!(matches_package_component(is_normal, eq_seg) == (is_normal && eq_seg));
}

#[kani::proof]
fn verify_cli_pkg_component_non_normal_rejected_exhaustive() {
    let eq_seg: bool = kani::any();
    assert!(!matches_package_component(false, eq_seg));
}

#[kani::proof]
fn verify_cli_logical_segment_count_ge_one_full_usize() {
    let pkg_segs: usize = kani::any();
    let total = logical_path_segment_count(pkg_segs);
    assert!(total >= 1);
    if pkg_segs < usize::MAX {
        assert!(total == pkg_segs + 1);
    } else {
        assert!(total == usize::MAX);
    }
}
