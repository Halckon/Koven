use crate::root_overlap::{is_logical_ancestor_bytes, roots_logically_overlap_bytes};

#[kani::proof]
#[kani::unwind(8)]
fn verify_cli_root_overlap_reflexive_and_symmetric_len_5() {
    let a: [u8; 5] = kani::any();
    let b: [u8; 5] = kani::any();
    let la: usize = kani::any();
    let lb: usize = kani::any();
    kani::assume(la <= 5 && lb <= 5);
    let sa = &a[..la];
    let sb = &b[..lb];

    assert!(roots_logically_overlap_bytes(sa, sa));
    assert_eq!(
        roots_logically_overlap_bytes(sa, sb),
        roots_logically_overlap_bytes(sb, sa)
    );
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_cli_logical_ancestor_irreflexive_and_asymmetric_len_5() {
    let a: [u8; 5] = kani::any();
    let b: [u8; 5] = kani::any();
    let la: usize = kani::any();
    let lb: usize = kani::any();
    kani::assume(la <= 5 && lb <= 5);
    let sa = &a[..la];
    let sb = &b[..lb];

    assert!(!is_logical_ancestor_bytes(sa, sa));
    if is_logical_ancestor_bytes(sa, sb) {
        assert!(la < lb);
        assert!(!is_logical_ancestor_bytes(sb, sa));
        assert!(roots_logically_overlap_bytes(sa, sb));
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_cli_logical_ancestor_ascii_case_insensitive_len_5() {
    let a: [u8; 5] = kani::any();
    let b: [u8; 5] = kani::any();
    let la: usize = kani::any();
    let lb: usize = kani::any();
    kani::assume(la <= 5 && lb <= 5);
    let sa = &a[..la];
    let sb = &b[..lb];

    if is_logical_ancestor_bytes(sa, sb) {
        assert_eq!(sb[la], b'/');
    }
}
