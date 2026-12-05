use crate::linker_outcome::{LinkerDecision, decide_linker_outcome};

#[kani::proof]
fn verify_cli_linker_outcome_cancel_precedence_full_i32() {
    let has_before: bool = kani::any();
    let sig_before: i32 = kani::any();
    let has_after: bool = kani::any();
    let sig_after: i32 = kani::any();
    let success: bool = kani::any();

    let before = if has_before { Some(sig_before) } else { None };
    let after = if has_after { Some(sig_after) } else { None };
    let decision = decide_linker_outcome(before, after, success);

    if has_before {
        assert_eq!(decision, LinkerDecision::Cancelled(sig_before));
    } else if has_after {
        assert_eq!(decision, LinkerDecision::Cancelled(sig_after));
    } else if success {
        assert_eq!(decision, LinkerDecision::Ok);
    } else {
        assert_eq!(decision, LinkerDecision::Failed);
    }
}

#[kani::proof]
fn verify_cli_linker_outcome_ok_iff_exhaustive() {
    let has_before: bool = kani::any();
    let sig_before: i32 = kani::any();
    let has_after: bool = kani::any();
    let sig_after: i32 = kani::any();
    let success: bool = kani::any();

    let before = if has_before { Some(sig_before) } else { None };
    let after = if has_after { Some(sig_after) } else { None };
    let decision = decide_linker_outcome(before, after, success);

    assert_eq!(
        decision == LinkerDecision::Ok,
        !has_before && !has_after && success
    );
}

#[kani::proof]
fn verify_cli_linker_outcome_never_ok_if_cancelled() {
    let sig: i32 = kani::any();
    let success: bool = kani::any();
    assert_ne!(
        decide_linker_outcome(Some(sig), None, success),
        LinkerDecision::Ok
    );
    assert_ne!(
        decide_linker_outcome(None, Some(sig), success),
        LinkerDecision::Ok
    );
}
