use super::*;

#[test]
fn invariant_loop_phase_transitions_are_exact() {
    assert!(is_valid_invariant_loop_shape(4, 4, 1, true, true));
    assert!(is_valid_invariant_loop_shape(4, 4, 2, true, true));
    assert!(!is_valid_invariant_loop_shape(5, 4, 1, true, true));
    assert!(!is_valid_invariant_loop_shape(4, 4, 3, true, true));
    let p1 = step_done_phase(0, DoneBlockOp::ProviderBorrowEnd).unwrap();
    let p2 = step_done_phase(p1, DoneBlockOp::InvokeOwner(0)).unwrap();
    let p3 = step_done_phase(p2, DoneBlockOp::DropOwner(0)).unwrap();
    assert!(is_done_phase_complete(p3, 1));
    assert!(!is_done_phase_complete(p3, 2));
    let p4 = step_done_phase(p3, DoneBlockOp::InvokeOwner(1)).unwrap();
    let p5 = step_done_phase(p4, DoneBlockOp::DropOwner(1)).unwrap();
    assert!(is_done_phase_complete(p5, 2));
    assert_eq!(step_done_phase(p5, DoneBlockOp::ProviderBorrowEnd), None);
    assert_eq!(step_done_phase(p5, DoneBlockOp::ScalarConst), Some(p5));
    assert_eq!(step_done_phase(p5, DoneBlockOp::Other), None);
}
