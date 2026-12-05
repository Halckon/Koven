use crate::unit_intake_gate::{
    CheckedProductKind, OwnershipRetryOutcome, UnitIntakeMode, decide_unit_ownership_retry,
    should_run_display_completion,
};

#[test]
fn unit_intake_gate_retry_and_display_completion() {
    assert_eq!(
        decide_unit_ownership_retry(UnitIntakeMode::Disabled, true, true, true),
        OwnershipRetryOutcome::IncompleteOwnership
    );
    assert_eq!(
        decide_unit_ownership_retry(UnitIntakeMode::Single, true, true, true),
        OwnershipRetryOutcome::PreparedResource
    );
    assert_eq!(
        decide_unit_ownership_retry(UnitIntakeMode::Single, false, false, true),
        OwnershipRetryOutcome::PreparedLoopResource
    );
    assert_eq!(
        decide_unit_ownership_retry(UnitIntakeMode::CrossFile, false, false, true),
        OwnershipRetryOutcome::IncompleteOwnership
    );
    assert!(should_run_display_completion(CheckedProductKind::Basic));
    assert!(!should_run_display_completion(
        CheckedProductKind::PreparedResource
    ));
}
