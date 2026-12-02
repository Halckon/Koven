use crate::format_args::{
    FormatArgsDecision, FormatCheckOutcome, classify_format_args, decide_format_outcome,
};

#[test]
fn format_args_and_outcomes_match_cli_contract() {
    assert_eq!(
        classify_format_args(1, false, false, false),
        FormatArgsDecision::FormatSingle
    );
    assert_eq!(
        classify_format_args(2, true, true, false),
        FormatArgsDecision::CheckSingle
    );
    assert_eq!(
        classify_format_args(1, true, false, false),
        FormatArgsDecision::UnknownOption
    );
    assert_eq!(
        classify_format_args(0, false, false, false),
        FormatArgsDecision::ExpectedSinglePath
    );
    assert_eq!(
        classify_format_args(2, true, true, true),
        FormatArgsDecision::ExpectedSinglePath
    );

    assert_eq!(
        decide_format_outcome(false, false),
        (FormatCheckOutcome::EmitFormatted, 0)
    );
    assert_eq!(
        decide_format_outcome(true, true),
        (FormatCheckOutcome::CheckClean, 0)
    );
    assert_eq!(
        decide_format_outcome(true, false),
        (FormatCheckOutcome::CheckDiffers, 1)
    );
}
