//! Kani 有界模型检验 harness：验证 `check_args` 的参数路由互斥性与退出码双射。

use crate::check_args::{
    CheckArgsDecision, CheckOutcomeKind, check_exit_code, classify_check_args,
};

#[kani::proof]
fn verify_cli_check_args_classification_full_usize() {
    let n: usize = kani::any();
    let f_opt: bool = kani::any();
    let f_proj: bool = kani::any();
    let f_root: bool = kani::any();
    let s_opt: bool = kani::any();
    let s_root: bool = kani::any();
    let t_opt: bool = kani::any();
    // Consistency of flag predicates.
    kani::assume(!f_proj || f_opt);
    kani::assume(!f_root || f_opt);
    kani::assume(!(f_proj && f_root));
    kani::assume(!s_root || s_opt);

    let d = classify_check_args(n, f_opt, f_proj, f_root, s_opt, s_root, t_opt);
    if n == 0 {
        assert_eq!(d, CheckArgsDecision::InvalidUsage);
    } else if n == 2 && f_proj && !s_opt {
        assert_eq!(d, CheckArgsDecision::ProjectManifest);
    } else if n == 1 && !f_opt {
        assert_eq!(d, CheckArgsDecision::SingleSource);
    } else if n == 3 && !f_opt && s_root && !t_opt {
        assert_eq!(d, CheckArgsDecision::SingleSourceWithRoot);
    } else if f_opt && !f_proj && !f_root {
        assert_eq!(d, CheckArgsDecision::UnknownOption);
    } else {
        assert_eq!(d, CheckArgsDecision::InvalidUsage);
    }
}

#[kani::proof]
fn verify_cli_check_args_arity_bounds() {
    let n: usize = kani::any();
    let f_opt: bool = kani::any();
    let f_proj: bool = kani::any();
    let f_root: bool = kani::any();
    let s_opt: bool = kani::any();
    let s_root: bool = kani::any();
    let t_opt: bool = kani::any();
    kani::assume(n >= 4);

    let d = classify_check_args(n, f_opt, f_proj, f_root, s_opt, s_root, t_opt);
    assert!(matches!(
        d,
        CheckArgsDecision::UnknownOption | CheckArgsDecision::InvalidUsage
    ));
}

#[kani::proof]
fn verify_cli_check_exit_code_bijection() {
    assert_eq!(check_exit_code(CheckOutcomeKind::Clean), 0);
    assert_eq!(check_exit_code(CheckOutcomeKind::Diagnostics), 1);
    assert_eq!(check_exit_code(CheckOutcomeKind::Operational), 2);
}
