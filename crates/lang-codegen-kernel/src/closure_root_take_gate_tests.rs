use crate::closure_root_take_gate::{
    RootTakeVerdict, SharedCaptureVerdict, check_root_take_ready, check_shared_capture_operand,
};

#[test]
fn root_take_and_shared_capture_gates() {
    assert_eq!(
        check_root_take_ready(true, true, true, true),
        RootTakeVerdict::AmbiguousCaptures
    );
    assert_eq!(
        check_root_take_ready(false, true, true, true),
        RootTakeVerdict::LoanInactive
    );
    assert_eq!(
        check_root_take_ready(true, false, false, true),
        RootTakeVerdict::OwnerLoanConflict
    );
    assert_eq!(
        check_root_take_ready(false, true, false, true),
        RootTakeVerdict::Ready
    );
    assert_eq!(
        check_shared_capture_operand(false, true),
        SharedCaptureVerdict::LoanInactive
    );
    assert_eq!(
        check_shared_capture_operand(true, true),
        SharedCaptureVerdict::OwnerLoanConflict
    );
    assert_eq!(
        check_shared_capture_operand(true, false),
        SharedCaptureVerdict::Valid
    );
}
