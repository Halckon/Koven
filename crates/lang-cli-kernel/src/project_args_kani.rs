use crate::project_args::{
    ProjectBuildArgsKind, ProjectRunArgsKind, classify_project_build_args,
    classify_project_run_args, status_after_project_cleanup,
};

#[kani::proof]
fn verify_cli_project_build_args_full_usize() {
    let argc: usize = kani::any();
    let a0: bool = kani::any();
    let a1: bool = kani::any();
    let a2: bool = kani::any();
    let a3: bool = kani::any();
    let a4: bool = kani::any();
    let a5: bool = kani::any();

    let kind = classify_project_build_args(argc, a0, a1, a2, a3, a4, a5);
    let expected_valid = argc == 6 && a0 && a1 && a2 && a3 && a4 && a5;
    assert_eq!(kind == ProjectBuildArgsKind::Valid, expected_valid);
    if argc != 6 {
        assert_eq!(kind, ProjectBuildArgsKind::InvalidUsage);
    }
}

#[kani::proof]
fn verify_cli_project_run_args_full_usize() {
    let argc: usize = kani::any();
    let a0: bool = kani::any();
    let a1: bool = kani::any();
    let a2: bool = kani::any();
    let a3: bool = kani::any();

    let kind = classify_project_run_args(argc, a0, a1, a2, a3);
    let expected_valid = argc == 4 && a0 && a1 && a2 && a3;
    assert_eq!(kind == ProjectRunArgsKind::Valid, expected_valid);
    if argc != 4 {
        assert_eq!(kind, ProjectRunArgsKind::InvalidUsage);
    }
}

#[kani::proof]
fn verify_cli_project_cleanup_status_full_u8() {
    let current: u8 = kani::any();
    let cleanup_ok: bool = kani::any();
    let next = status_after_project_cleanup(current, cleanup_ok);

    if cleanup_ok {
        assert_eq!(next, current);
    } else if current == 0 {
        assert_eq!(next, 1);
    } else {
        assert_eq!(next, current);
    }
}
