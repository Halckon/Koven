use crate::stage_reserve_retry::{
    STAGE_RESERVE_MAX_ATTEMPTS, StageReserveAction, classify_stage_reserve_attempt,
};

#[kani::proof]
fn verify_cli_stage_reserve_ok_and_non_exists_full_usize() {
    let already_exists: bool = kani::any();
    let attempt: usize = kani::any();
    let max_attempts: usize = kani::any();
    assert!(
        classify_stage_reserve_attempt(true, already_exists, attempt, max_attempts)
            == StageReserveAction::Created
    );
    assert!(
        classify_stage_reserve_attempt(false, false, attempt, max_attempts)
            == StageReserveAction::PropagateError
    );
}

#[kani::proof]
fn verify_cli_stage_reserve_retry_vs_exhausted_full_usize() {
    let attempt: usize = kani::any();
    let max_attempts: usize = kani::any();
    let action = classify_stage_reserve_attempt(false, true, attempt, max_attempts);
    if attempt.saturating_add(1) < max_attempts {
        assert!(action == StageReserveAction::Retry);
    } else {
        assert!(action == StageReserveAction::Exhausted);
    }
}

#[kani::proof]
fn verify_cli_stage_reserve_last_attempt_exhausted() {
    assert!(STAGE_RESERVE_MAX_ATTEMPTS == 128);
    assert!(
        classify_stage_reserve_attempt(
            false,
            true,
            STAGE_RESERVE_MAX_ATTEMPTS - 1,
            STAGE_RESERVE_MAX_ATTEMPTS
        ) == StageReserveAction::Exhausted
    );
}
