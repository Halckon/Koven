use crate::check_args::{
    CheckArgsDecision, CheckOutcomeKind, check_exit_code, classify_check_args,
};

#[test]
fn check_args_and_exit_codes_match_contract() {
    assert_eq!(
        classify_check_args(2, true, true, false, false, false, false),
        CheckArgsDecision::ProjectManifest
    );
    assert_eq!(
        classify_check_args(1, false, false, false, false, false, false),
        CheckArgsDecision::SingleSource
    );
    assert_eq!(
        classify_check_args(3, false, false, false, true, true, false),
        CheckArgsDecision::SingleSourceWithRoot
    );
    assert_eq!(
        classify_check_args(1, true, false, false, false, false, false),
        CheckArgsDecision::UnknownOption
    );
    assert_eq!(
        classify_check_args(0, false, false, false, false, false, false),
        CheckArgsDecision::InvalidUsage
    );

    assert_eq!(check_exit_code(CheckOutcomeKind::Clean), 0);
    assert_eq!(check_exit_code(CheckOutcomeKind::Diagnostics), 1);
    assert_eq!(check_exit_code(CheckOutcomeKind::Operational), 2);
}
