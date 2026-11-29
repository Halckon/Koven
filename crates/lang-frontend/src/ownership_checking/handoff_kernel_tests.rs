use super::{
    OwnedCompilationUnitViewError,
    handoff_kernel::{validate_owned_handoff_gate, validate_source_analysis_gate},
};

#[test]
fn source_analysis_gate_prioritizes_mismatched_source_over_analysis() {
    assert_eq!(
        validate_source_analysis_gate(false, false, false),
        Err(OwnedCompilationUnitViewError::MismatchedSource)
    );
    assert_eq!(
        validate_source_analysis_gate(false, true, true),
        Err(OwnedCompilationUnitViewError::MismatchedSource)
    );
    assert_eq!(
        validate_source_analysis_gate(true, false, true),
        Err(OwnedCompilationUnitViewError::MismatchedAnalysis)
    );
    assert_eq!(
        validate_source_analysis_gate(true, true, false),
        Err(OwnedCompilationUnitViewError::MismatchedAnalysis)
    );
    assert_eq!(validate_source_analysis_gate(true, true, true), Ok(()));
}

#[test]
fn owned_handoff_gate_preserves_errors_and_requires_ownership_match() {
    assert_eq!(
        validate_owned_handoff_gate(Err(OwnedCompilationUnitViewError::MismatchedSource), false),
        Err(OwnedCompilationUnitViewError::MismatchedSource)
    );
    assert_eq!(
        validate_owned_handoff_gate(Err(OwnedCompilationUnitViewError::MismatchedAnalysis), true),
        Err(OwnedCompilationUnitViewError::MismatchedAnalysis)
    );
    assert_eq!(
        validate_owned_handoff_gate(Ok(()), false),
        Err(OwnedCompilationUnitViewError::MismatchedAnalysis)
    );
    assert_eq!(validate_owned_handoff_gate(Ok(()), true), Ok(()));
}
