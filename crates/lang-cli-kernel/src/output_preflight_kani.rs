use crate::output_preflight::{OutputPreflightDecision, classify_output_preflight};

#[kani::proof]
fn verify_cli_output_preflight_overlap_precedence_exhaustive() {
    let exists: bool = kani::any();
    let not_found: bool = kani::any();
    assert!(
        classify_output_preflight(true, exists, not_found)
            == OutputPreflightDecision::ManifestOverlap
    );
}

#[kani::proof]
fn verify_cli_output_preflight_exists_precedes_not_found_exhaustive() {
    let not_found: bool = kani::any();
    assert!(
        classify_output_preflight(false, true, not_found) == OutputPreflightDecision::AlreadyExists
    );
}

#[kani::proof]
fn verify_cli_output_preflight_available_iff_exhaustive() {
    let overlap: bool = kani::any();
    let exists: bool = kani::any();
    let not_found: bool = kani::any();
    assert!(
        (classify_output_preflight(overlap, exists, not_found)
            == OutputPreflightDecision::Available)
            == (!overlap && !exists && not_found)
    );
}
