//! Kani 有界模型检验 harness：验证 `range_type_uses_kernel` 的 4 道 N1a 使用位置门禁与短路求值。

use crate::{
    parser::{ParameterModeMarker, VariableKind},
    source::Span,
};

use super::range_type_uses_kernel::{
    range_constant_is_forbidden_by, range_explicit_result_missing_source_by,
    range_local_requires_borrow_val_by, range_param_is_forbidden_by,
};

fn any_mode_marker() -> Option<ParameterModeMarker> {
    let span = Span::synthetic_for_verification();
    match kani::any::<u8>() % 4 {
        0 => None,
        1 => Some(ParameterModeMarker::Borrow(span)),
        2 => Some(ParameterModeMarker::Own(span)),
        _ => Some(ParameterModeMarker::Inout(span)),
    }
}

fn any_variable_kind() -> VariableKind {
    let span = Span::synthetic_for_verification();
    match kani::any::<u8>() % 4 {
        0 => VariableKind::Val,
        1 => VariableKind::Var,
        2 => VariableKind::BorrowVal(span),
        _ => VariableKind::BorrowVar(span),
    }
}

#[kani::proof]
fn verify_range_param_mode_forbidden_and_short_circuit_exhaustive() {
    let mode = any_mode_marker();
    let has_range: bool = kani::any();
    let mut query_called = false;

    let res = range_param_is_forbidden_by(mode, || {
        query_called = true;
        has_range
    });

    let forbidden_mode = matches!(
        mode,
        Some(ParameterModeMarker::Own(_) | ParameterModeMarker::Inout(_))
    );
    assert_eq!(query_called, forbidden_mode);
    assert_eq!(res, forbidden_mode && has_range);
}

#[kani::proof]
fn verify_range_local_and_constant_gates_short_circuit_exhaustive() {
    let kind = any_variable_kind();
    let ty_has: bool = kani::any();
    let init_has: bool = kani::any();

    let mut local_ty_called = false;
    let mut local_init_called = false;
    let local_res = range_local_requires_borrow_val_by(
        kind,
        || {
            local_ty_called = true;
            ty_has
        },
        || {
            local_init_called = true;
            init_has
        },
    );

    let non_borrow_val = !matches!(
        kind,
        VariableKind::BorrowVal(_) | VariableKind::BorrowVar(_)
    );
    assert_eq!(local_ty_called, non_borrow_val);
    assert_eq!(local_init_called, non_borrow_val && !ty_has);
    assert_eq!(local_res, non_borrow_val && (ty_has || init_has));

    let mut const_init_called = false;
    let const_res = range_constant_is_forbidden_by(
        || ty_has,
        || {
            const_init_called = true;
            init_has
        },
    );
    assert_eq!(const_init_called, !ty_has);
    assert_eq!(const_res, ty_has || init_has);
}

#[kani::proof]
fn verify_range_explicit_result_missing_source_short_circuit_exhaustive() {
    let has_source: bool = kani::any();
    let ret_has_range: bool = kani::any();
    let mut query_called = false;

    let res = range_explicit_result_missing_source_by(has_source, || {
        query_called = true;
        ret_has_range
    });

    assert_eq!(query_called, !has_source);
    assert_eq!(res, !has_source && ret_has_range);
}
