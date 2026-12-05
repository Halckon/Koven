use crate::linker_outcome::{LinkerDecision, decide_linker_outcome};

#[test]
fn linker_outcome_enforces_cancellation_precedence() {
    assert_eq!(
        decide_linker_outcome(Some(15), Some(2), true),
        LinkerDecision::Cancelled(15)
    );
    assert_eq!(
        decide_linker_outcome(None, Some(2), true),
        LinkerDecision::Cancelled(2)
    );
    assert_eq!(decide_linker_outcome(None, None, true), LinkerDecision::Ok);
    assert_eq!(
        decide_linker_outcome(None, None, false),
        LinkerDecision::Failed
    );
}
