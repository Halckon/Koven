use super::unit_display_completion_kernel::{
    display_completion_eligible_by, display_completion_identity_valid_by,
    should_include_explicit_call_by,
};

#[test]
fn identity_and_eligibility_gates_short_circuit_strictly() {
    assert!(!display_completion_identity_valid_by(
        || false,
        || panic!("owned_matches_raw must not run when typed is incompatible"),
    ));
    assert!(display_completion_identity_valid_by(|| true, || true));

    assert!(display_completion_eligible_by(
        || true,
        || true,
        || true,
        || true,
        || panic!("has_constant_control must not run when basic types already hold"),
    ));
    assert!(!display_completion_eligible_by(
        || true,
        || false,
        || panic!("deferred_empty must not run when diagnostics exist"),
        || panic!("valid_basic_types must not run"),
        || panic!("has_constant_control must not run"),
    ));
    assert!(display_completion_eligible_by(
        || true,
        || true,
        || true,
        || false,
        || true,
    ));
}

#[test]
fn explicit_call_filter_short_circuits_and_accepts_none_or_some_true() {
    assert!(!should_include_explicit_call_by(false, || {
        panic!("may_dispatch must not run when call site was not entered");
    }));
    assert!(!should_include_explicit_call_by(true, || Some(false)));
    assert!(should_include_explicit_call_by(true, || None));
    assert!(should_include_explicit_call_by(true, || Some(true)));
}
