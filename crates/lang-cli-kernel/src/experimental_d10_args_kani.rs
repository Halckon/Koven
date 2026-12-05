use crate::experimental_d10_args::{
    D10ObjectArgsKind, D10OutputPathCheck, classify_d10_object_args, d10_failure_exit_code,
    d10_output_path_guard,
};

#[kani::proof]
fn verify_cli_d10_object_args_full_usize() {
    let argc: usize = kani::any();
    let e: bool = kani::any();
    let o: bool = kani::any();
    let v: bool = kani::any();
    let kind = classify_d10_object_args(argc, e, o, v);
    assert_eq!(kind == D10ObjectArgsKind::Valid, argc == 5 && e && o && v);
    if argc != 5 {
        assert_eq!(kind, D10ObjectArgsKind::InvalidUsage);
    }
}

#[kani::proof]
fn verify_cli_d10_output_path_guard_exhaustive() {
    let init: bool = kani::any();
    let name: bool = kani::any();
    let dir: bool = kani::any();
    let ov: bool = kani::any();
    let res: bool = kani::any();
    let check = d10_output_path_guard(init, name, dir, ov, res);
    assert_eq!(
        check == D10OutputPathCheck::Ok,
        !init && name && dir && !ov && !res
    );
}

#[kani::proof]
fn verify_cli_d10_failure_exit_code_exhaustive() {
    let diag: bool = kani::any();
    let code = d10_failure_exit_code(diag);
    assert!(code == 1 || code == 2);
    assert_eq!(code == 1, diag);
}
