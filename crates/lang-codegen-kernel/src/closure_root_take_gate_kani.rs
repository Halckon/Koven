use crate::closure_root_take_gate::{
    RootTakeVerdict, SharedCaptureVerdict, check_root_take_ready, check_shared_capture_operand,
};

#[kani::proof]
fn verify_codegen_root_take_ready_iff() {
    let diff: bool = kani::any();
    let overlap: bool = kani::any();
    let inactive: bool = kani::any();
    let holder: bool = kani::any();
    assert_eq!(
        check_root_take_ready(diff, overlap, inactive, holder) == RootTakeVerdict::Ready,
        !(diff && overlap) && !inactive && !(diff && holder)
    );
}

#[kani::proof]
fn verify_codegen_root_take_same_owner_ignores_overlap_and_holder() {
    let overlap: bool = kani::any();
    let inactive: bool = kani::any();
    let holder: bool = kani::any();
    assert_eq!(
        check_root_take_ready(false, overlap, inactive, holder),
        if inactive {
            RootTakeVerdict::LoanInactive
        } else {
            RootTakeVerdict::Ready
        }
    );
}

#[kani::proof]
fn verify_codegen_shared_capture_operand_valid_iff() {
    let active: bool = kani::any();
    let holder: bool = kani::any();
    assert_eq!(
        check_shared_capture_operand(active, holder) == SharedCaptureVerdict::Valid,
        active && !holder
    );
}
