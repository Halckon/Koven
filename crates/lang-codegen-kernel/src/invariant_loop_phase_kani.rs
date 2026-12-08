use super::*;

#[kani::proof]
fn verify_loop_shape_four_block_and_owner_bound() {
    let bc: usize = kani::any();
    let dc: usize = kani::any();
    let oc: usize = kani::any();
    let bh: bool = kani::any();
    let re: bool = kani::any();
    if is_valid_invariant_loop_shape(bc, dc, oc, bh, re) {
        assert!(bc == 4 && dc == 4 && (oc == 1 || oc == 2) && bh && re);
    }
}

#[kani::proof]
fn verify_done_phase_single_owner_sequence() {
    let p1 = step_done_phase(0, DoneBlockOp::ProviderBorrowEnd).unwrap();
    let p2 = step_done_phase(p1, DoneBlockOp::InvokeOwner(0)).unwrap();
    let p3 = step_done_phase(p2, DoneBlockOp::DropOwner(0)).unwrap();
    assert!(is_done_phase_complete(p3, 1));
    assert!(step_done_phase(1, DoneBlockOp::DropOwner(0)).is_none());
    assert!(step_done_phase(2, DoneBlockOp::InvokeOwner(0)).is_none());
}

#[kani::proof]
fn verify_done_phase_two_owner_sequence() {
    let p: usize = kani::any();
    kani::assume(p < 16);
    assert_eq!(step_done_phase(p, DoneBlockOp::ScalarConst), Some(p));
    assert_eq!(step_done_phase(p, DoneBlockOp::Other), None);
    if p != 0 {
        assert_eq!(step_done_phase(p, DoneBlockOp::ProviderBorrowEnd), None);
    }
}
