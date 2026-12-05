use crate::physical_root_overlap::physical_roots_overlap;

#[kani::proof]
fn verify_cli_physical_overlap_symmetric_exhaustive() {
    let a: bool = kani::any();
    let b: bool = kani::any();
    assert!(physical_roots_overlap(a, b) == physical_roots_overlap(b, a));
}

#[kani::proof]
fn verify_cli_physical_overlap_reflexive_exhaustive() {
    assert!(physical_roots_overlap(true, true));
}

#[kani::proof]
fn verify_cli_physical_overlap_disjoint_iff_exhaustive() {
    let a: bool = kani::any();
    let b: bool = kani::any();
    assert!(!physical_roots_overlap(a, b) == (!a && !b));
}
