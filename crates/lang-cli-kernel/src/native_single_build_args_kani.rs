use crate::native_single_build_args::{NativeSingleBuildShape, classify_native_single_build_shape};

#[kani::proof]
fn verify_cli_single_build_arity_guards_full_usize() {
    let len: usize = kani::any();
    let arg0_opt: bool = kani::any();
    let arg0_known: bool = kani::any();
    let r1: bool = kani::any();
    let e1: bool = kani::any();
    let o1: bool = kani::any();
    let a1_opt: bool = kani::any();
    let a2_opt: bool = kani::any();
    let e3: bool = kani::any();
    let o3: bool = kani::any();
    let a3_opt: bool = kani::any();
    let a4_opt: bool = kani::any();
    let o5: bool = kani::any();
    let a6_opt: bool = kani::any();

    let res = classify_native_single_build_shape(
        len, arg0_opt, arg0_known, r1, e1, o1, a1_opt, a2_opt, e3, o3, a3_opt, a4_opt, o5, a6_opt,
    );
    if len == 0 {
        assert!(res == NativeSingleBuildShape::InvalidUsage);
    }
    if len != 3 && len != 5 && len != 7 {
        assert!(
            res == NativeSingleBuildShape::UnknownOption
                || res == NativeSingleBuildShape::InvalidUsage
        );
    }
}

#[kani::proof]
fn verify_cli_single_build_minimal_shape_exhaustive() {
    let a0_known: bool = kani::any();
    let r1: bool = kani::any();
    let e1: bool = kani::any();
    let a1_opt: bool = kani::any();
    let e3: bool = kani::any();
    let o3: bool = kani::any();
    let a3_opt: bool = kani::any();
    let a4_opt: bool = kani::any();
    let o5: bool = kani::any();
    let a6_opt: bool = kani::any();
    assert!(
        classify_native_single_build_shape(
            3, false, a0_known, r1, e1, true, a1_opt, false, e3, o3, a3_opt, a4_opt, o5, a6_opt
        ) == NativeSingleBuildShape::Minimal
    );
}

#[kani::proof]
fn verify_cli_single_build_unknown_option_exhaustive() {
    let r1: bool = kani::any();
    let e1: bool = kani::any();
    let o1: bool = kani::any();
    let a1_opt: bool = kani::any();
    let a2_opt: bool = kani::any();
    let e3: bool = kani::any();
    let o3: bool = kani::any();
    let a3_opt: bool = kani::any();
    let a4_opt: bool = kani::any();
    let o5: bool = kani::any();
    let a6_opt: bool = kani::any();
    assert!(
        classify_native_single_build_shape(
            2, true, false, r1, e1, o1, a1_opt, a2_opt, e3, o3, a3_opt, a4_opt, o5, a6_opt
        ) == NativeSingleBuildShape::UnknownOption
    );
}
