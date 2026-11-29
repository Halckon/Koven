use crate::{
    parser::{ParameterModeMarker, VariableKind},
    source::Span,
};

use super::range_type_uses_kernel::{
    range_constant_is_forbidden_by, range_explicit_result_missing_source_by,
    range_local_requires_borrow_val_by, range_param_is_forbidden_by,
};

#[test]
fn param_and_explicit_result_gates_short_circuit_before_type_queries() {
    let span = Span::synthetic_for_verification();
    assert!(!range_param_is_forbidden_by(None, || {
        panic!("has_range_ref must not run for implicit borrow parameter");
    }));
    assert!(!range_param_is_forbidden_by(
        Some(ParameterModeMarker::Borrow(span)),
        || panic!("has_range_ref must not run for explicit borrow parameter"),
    ));
    assert!(range_param_is_forbidden_by(
        Some(ParameterModeMarker::Own(span)),
        || true,
    ));
    assert!(range_param_is_forbidden_by(
        Some(ParameterModeMarker::Inout(span)),
        || true,
    ));
    assert!(!range_param_is_forbidden_by(
        Some(ParameterModeMarker::Own(span)),
        || false,
    ));

    assert!(!range_explicit_result_missing_source_by(true, || {
        panic!("return_type_has_range must not run when result_source is present");
    }));
    assert!(range_explicit_result_missing_source_by(false, || true));
    assert!(!range_explicit_result_missing_source_by(false, || false));
}

#[test]
fn local_and_constant_gates_short_circuit_strictly() {
    let span = Span::synthetic_for_verification();
    assert!(!range_local_requires_borrow_val_by(
        VariableKind::BorrowVal(span),
        || panic!("type_has_range must not run for borrow val"),
        || panic!("init_has_range must not run for borrow val"),
    ));
    assert!(range_local_requires_borrow_val_by(
        VariableKind::Val,
        || true,
        || panic!("init_has_range must not run when type annotation already contains range"),
    ));
    assert!(range_local_requires_borrow_val_by(
        VariableKind::Var,
        || false,
        || true,
    ));
    assert!(!range_local_requires_borrow_val_by(
        VariableKind::Val,
        || false,
        || false,
    ));

    assert!(range_constant_is_forbidden_by(
        || true,
        || panic!("init_has_range must not run when const type annotation already contains range"),
    ));
    assert!(range_constant_is_forbidden_by(|| false, || true));
    assert!(!range_constant_is_forbidden_by(|| false, || false));
}
