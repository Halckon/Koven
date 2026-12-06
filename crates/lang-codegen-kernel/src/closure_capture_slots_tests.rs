use crate::closure_capture_slots::{
    ClosureCaptureHeaderReport, ClosureEnvStatus, check_closure_capture_header,
    is_closure_slot_aligned,
};

#[test]
fn closure_capture_header_cases() {
    assert_eq!(
        check_closure_capture_header(2, Some(2)),
        ClosureCaptureHeaderReport {
            empty_captures: false,
            env_status: ClosureEnvStatus::Valid,
        }
    );
    assert_eq!(
        check_closure_capture_header(0, None),
        ClosureCaptureHeaderReport {
            empty_captures: true,
            env_status: ClosureEnvStatus::MissingEnvironment,
        }
    );
    assert_eq!(
        check_closure_capture_header(2, Some(1)),
        ClosureCaptureHeaderReport {
            empty_captures: false,
            env_status: ClosureEnvStatus::SlotCountMismatch,
        }
    );
    assert!(is_closure_slot_aligned(true));
    assert!(!is_closure_slot_aligned(false));
}
