use crate::output_preflight::{OutputPreflightDecision, classify_output_preflight};

#[test]
fn output_preflight_precedence_and_cases() {
    assert_eq!(
        classify_output_preflight(true, true, true),
        OutputPreflightDecision::ManifestOverlap
    );
    assert_eq!(
        classify_output_preflight(false, true, true),
        OutputPreflightDecision::AlreadyExists
    );
    assert_eq!(
        classify_output_preflight(false, false, true),
        OutputPreflightDecision::Available
    );
    assert_eq!(
        classify_output_preflight(false, false, false),
        OutputPreflightDecision::InspectError
    );
}
