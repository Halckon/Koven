use crate::build_plan_args::{
    NativeBuildArgsKind, NativeRunArgsKind, classify_native_build_args, classify_native_run_args,
};

#[kani::proof]
fn verify_cli_native_build_args_classification_full_usize() {
    let argc: usize = kani::any();
    let proj: bool = kani::any();
    let unk: bool = kani::any();
    let v7: bool = kani::any();
    let v5r: bool = kani::any();
    let v5e: bool = kani::any();
    let v3: bool = kani::any();

    let kind = classify_native_build_args(argc, proj, unk, v7, v5r, v5e, v3);
    if proj {
        assert_eq!(kind, NativeBuildArgsKind::DelegateProject);
    } else if argc >= 8 {
        assert!(matches!(
            kind,
            NativeBuildArgsKind::UnknownOption | NativeBuildArgsKind::InvalidUsage
        ));
    } else if argc == 0 {
        assert_eq!(kind, NativeBuildArgsKind::InvalidUsage);
    }
}

#[kani::proof]
fn verify_cli_native_run_args_classification_full_usize() {
    let argc: usize = kani::any();
    let proj: bool = kani::any();
    let unk: bool = kani::any();
    let v5: bool = kani::any();
    let v3r: bool = kani::any();
    let v3e: bool = kani::any();
    let v1: bool = kani::any();

    let kind = classify_native_run_args(argc, proj, unk, v5, v3r, v3e, v1);
    if proj {
        assert_eq!(kind, NativeRunArgsKind::DelegateProject);
    } else if argc >= 6 {
        assert!(matches!(
            kind,
            NativeRunArgsKind::UnknownOption | NativeRunArgsKind::InvalidUsage
        ));
    } else if argc == 0 {
        assert_eq!(kind, NativeRunArgsKind::InvalidUsage);
    }
}

#[kani::proof]
fn verify_cli_native_args_project_delegation_precedence() {
    let argc: usize = kani::any();
    let unk: bool = kani::any();
    let a: bool = kani::any();
    let b: bool = kani::any();
    let c: bool = kani::any();
    let d: bool = kani::any();
    assert_eq!(
        classify_native_build_args(argc, true, unk, a, b, c, d),
        NativeBuildArgsKind::DelegateProject
    );
    assert_eq!(
        classify_native_run_args(argc, true, unk, a, b, c, d),
        NativeRunArgsKind::DelegateProject
    );
}
