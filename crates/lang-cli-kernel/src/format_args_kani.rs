//! Kani 有界模型检验 harness：验证 `format_args` 的参数分类与 `--check` 退出码状态机。

use crate::format_args::{
    FormatArgsDecision, FormatCheckOutcome, classify_format_args, decide_format_outcome,
};

#[kani::proof]
fn verify_cli_format_args_classification_full_usize() {
    let n: usize = kani::any();
    let f_opt: bool = kani::any();
    let f_chk: bool = kani::any();
    let s_opt: bool = kani::any();
    // `--check` starts with `-`, so f_chk => f_opt.
    kani::assume(!f_chk || f_opt);

    let d = classify_format_args(n, f_opt, f_chk, s_opt);
    if n == 0 {
        assert_eq!(d, FormatArgsDecision::ExpectedSinglePath);
    } else if n == 1 && !f_opt {
        assert_eq!(d, FormatArgsDecision::FormatSingle);
    } else if n == 2 && f_chk && !s_opt {
        assert_eq!(d, FormatArgsDecision::CheckSingle);
    } else if f_opt && !f_chk {
        assert_eq!(d, FormatArgsDecision::UnknownOption);
    } else {
        assert_eq!(d, FormatArgsDecision::ExpectedSinglePath);
    }
}

#[kani::proof]
fn verify_cli_format_outcome_and_exit_code_exhaustive() {
    let check_mode: bool = kani::any();
    let unchanged: bool = kani::any();

    let (outcome, status) = decide_format_outcome(check_mode, unchanged);
    assert!(status <= 1);
    assert_eq!(status == 1, check_mode && !unchanged);
    if !check_mode {
        assert_eq!(outcome, FormatCheckOutcome::EmitFormatted);
        assert_eq!(status, 0);
    } else if unchanged {
        assert_eq!(outcome, FormatCheckOutcome::CheckClean);
        assert_eq!(status, 0);
    } else {
        assert_eq!(outcome, FormatCheckOutcome::CheckDiffers);
        assert_eq!(status, 1);
    }
}

#[kani::proof]
fn verify_cli_format_option_path_never_accepted_as_file() {
    let n: usize = kani::any();
    let f_chk: bool = kani::any();
    // If single arg is an option, never FormatSingle.
    assert_ne!(
        classify_format_args(1, true, f_chk, false),
        FormatArgsDecision::FormatSingle
    );
    // If second arg is an option, never CheckSingle.
    assert_ne!(
        classify_format_args(n, true, true, true),
        FormatArgsDecision::CheckSingle
    );
}
