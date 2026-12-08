use crate::scoped_worker_gate::{scoped_pack_shape_valid, scoped_worker_header_valid};

#[kani::proof]
fn verify_codegen_scoped_pack_shape_valid_iff() {
    let pe: bool = kani::any();
    let re: bool = kani::any();
    let nr: bool = kani::any();
    let cn: bool = kani::any();
    let ca: bool = kani::any();
    let rc: bool = kani::any();
    assert_eq!(
        scoped_pack_shape_valid(pe, re, nr, cn, ca, rc),
        pe && re && !nr && cn && ca && rc
    );
}

#[kani::proof]
fn verify_codegen_scoped_worker_two_owners_require_distinct() {
    let all_c: bool = kani::any();
    let has_recv: bool = kani::any();
    let has_ret: bool = kani::any();
    let has_br: bool = kani::any();
    let has_cr: bool = kani::any();
    let nr: bool = kani::any();
    assert!(!scoped_worker_header_valid(
        2, false, all_c, has_recv, has_ret, has_br, has_cr, nr
    ));
}

#[kani::proof]
fn verify_codegen_scoped_worker_one_owner_ignores_distinct_flag() {
    let d1: bool = kani::any();
    let d2: bool = kani::any();
    let all_c: bool = kani::any();
    let has_recv: bool = kani::any();
    let has_ret: bool = kani::any();
    let has_br: bool = kani::any();
    let has_cr: bool = kani::any();
    let nr: bool = kani::any();
    assert_eq!(
        scoped_worker_header_valid(1, d1, all_c, has_recv, has_ret, has_br, has_cr, nr),
        scoped_worker_header_valid(1, d2, all_c, has_recv, has_ret, has_br, has_cr, nr)
    );
}
