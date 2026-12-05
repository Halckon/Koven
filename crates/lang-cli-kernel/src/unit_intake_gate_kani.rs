use crate::unit_intake_gate::{
    CheckedProductKind, OwnershipRetryOutcome, UnitIntakeMode, decide_unit_ownership_retry,
    should_run_display_completion,
};

#[kani::proof]
fn verify_cli_unit_intake_disabled_always_incomplete_exhaustive() {
    let a: bool = kani::any();
    let b: bool = kani::any();
    let c: bool = kani::any();
    assert_eq!(
        decide_unit_ownership_retry(UnitIntakeMode::Disabled, a, b, c),
        OwnershipRetryOutcome::IncompleteOwnership
    );
}

#[kani::proof]
fn verify_cli_unit_intake_loop_requires_single_exhaustive() {
    let mode_idx: u8 = kani::any();
    kani::assume(mode_idx < 3);
    let mode = match mode_idx {
        0 => UnitIntakeMode::Disabled,
        1 => UnitIntakeMode::Single,
        _ => UnitIntakeMode::CrossFile,
    };
    let a: bool = kani::any();
    let b: bool = kani::any();
    let c: bool = kani::any();
    let out = decide_unit_ownership_retry(mode, a, b, c);
    if out == OwnershipRetryOutcome::PreparedLoopResource {
        assert_eq!(mode, UnitIntakeMode::Single);
        assert!(c);
    }
}

#[kani::proof]
fn verify_cli_unit_display_completion_partition_exhaustive() {
    assert!(should_run_display_completion(CheckedProductKind::Basic));
    assert!(should_run_display_completion(CheckedProductKind::Constant));
    assert!(!should_run_display_completion(
        CheckedProductKind::PreparedResource
    ));
    assert!(!should_run_display_completion(
        CheckedProductKind::PreparedLoopResource
    ));
}
