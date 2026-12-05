use crate::native_single_run_args::{NativeSingleRunShape, classify_native_single_run_shape};

#[kani::proof]
fn verify_cli_single_run_arity_guards_full_usize() {
    let len: usize = kani::any();
    let arg0_opt: bool = kani::any();
    let arg0_known: bool = kani::any();
    let r1: bool = kani::any();
    let e1: bool = kani::any();
    let a2_opt: bool = kani::any();
    let e3: bool = kani::any();
    let a4_opt: bool = kani::any();

    let res =
        classify_native_single_run_shape(len, arg0_opt, arg0_known, r1, e1, a2_opt, e3, a4_opt);
    if len == 0 {
        assert!(res == NativeSingleRunShape::InvalidUsage);
    }
    if len != 1 && len != 3 && len != 5 {
        assert!(
            res == NativeSingleRunShape::UnknownOption || res == NativeSingleRunShape::InvalidUsage
        );
    }
}

#[kani::proof]
fn verify_cli_single_run_minimal_shape_exhaustive() {
    let a0_known: bool = kani::any();
    let r1: bool = kani::any();
    let e1: bool = kani::any();
    let a2_opt: bool = kani::any();
    let e3: bool = kani::any();
    let a4_opt: bool = kani::any();
    assert!(
        classify_native_single_run_shape(1, false, a0_known, r1, e1, a2_opt, e3, a4_opt)
            == NativeSingleRunShape::Minimal
    );
}

#[kani::proof]
fn verify_cli_single_run_unknown_option_exhaustive() {
    let r1: bool = kani::any();
    let e1: bool = kani::any();
    let a2_opt: bool = kani::any();
    let e3: bool = kani::any();
    let a4_opt: bool = kani::any();
    assert!(
        classify_native_single_run_shape(1, true, false, r1, e1, a2_opt, e3, a4_opt)
            == NativeSingleRunShape::UnknownOption
    );
}
