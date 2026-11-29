//! Kani 有界模型检验 harness：验证 `unit_display_completion_kernel` 的三道短路门。

use super::unit_display_completion_kernel::{
    display_completion_eligible_by, display_completion_identity_valid_by,
    should_include_explicit_call_by,
};

fn any_opt_bool() -> Option<bool> {
    match kani::any::<u8>() % 3 {
        0 => None,
        1 => Some(false),
        _ => Some(true),
    }
}

#[kani::proof]
fn verify_display_completion_identity_gate_short_circuit_exhaustive() {
    let a: bool = kani::any();
    let b: bool = kani::any();
    let mut b_called = false;

    let res = display_completion_identity_valid_by(
        || a,
        || {
            b_called = true;
            b
        },
    );

    assert_eq!(res, a && b);
    assert_eq!(b_called, a);
}

#[kani::proof]
fn verify_display_completion_eligible_gate_short_circuit_exhaustive() {
    let f: bool = kani::any();
    let d: bool = kani::any();
    let def: bool = kani::any();
    let basic: bool = kani::any();
    let cnst: bool = kani::any();

    let mut d_called = false;
    let mut def_called = false;
    let mut basic_called = false;
    let mut cnst_called = false;

    let res = display_completion_eligible_by(
        || f,
        || {
            d_called = true;
            d
        },
        || {
            def_called = true;
            def
        },
        || {
            basic_called = true;
            basic
        },
        || {
            cnst_called = true;
            cnst
        },
    );

    assert_eq!(res, f && d && def && (basic || cnst));
    assert_eq!(d_called, f);
    assert_eq!(def_called, f && d);
    assert_eq!(basic_called, f && d && def);
    assert_eq!(cnst_called, f && d && def && !basic);
}

#[kani::proof]
fn verify_should_include_explicit_call_short_circuit_exhaustive() {
    let entered: bool = kani::any();
    let dispatch = any_opt_bool();
    let mut dispatch_called = false;

    let res = should_include_explicit_call_by(entered, || {
        dispatch_called = true;
        dispatch
    });

    assert_eq!(dispatch_called, entered);
    assert_eq!(res, entered && dispatch != Some(false));
}
