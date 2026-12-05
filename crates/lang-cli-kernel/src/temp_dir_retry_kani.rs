use crate::temp_dir_retry::{
    TEMP_DIR_MAX_ATTEMPTS, TempDirAttemptAction, classify_temp_dir_attempt,
};

#[kani::proof]
fn verify_cli_temp_dir_ok_and_non_exists_full_usize() {
    let already_exists: bool = kani::any();
    let attempt: usize = kani::any();
    let max_attempts: usize = kani::any();
    assert!(
        classify_temp_dir_attempt(true, already_exists, attempt, max_attempts)
            == TempDirAttemptAction::Created
    );
    assert!(
        classify_temp_dir_attempt(false, false, attempt, max_attempts)
            == TempDirAttemptAction::PropagateError
    );
}

#[kani::proof]
fn verify_cli_temp_dir_retry_vs_exhausted_full_usize() {
    let attempt: usize = kani::any();
    let max_attempts: usize = kani::any();
    let action = classify_temp_dir_attempt(false, true, attempt, max_attempts);
    if attempt.saturating_add(1) < max_attempts {
        assert!(action == TempDirAttemptAction::Retry);
    } else {
        assert!(action == TempDirAttemptAction::Exhausted);
    }
}

#[kani::proof]
fn verify_cli_temp_dir_last_attempt_exhausted() {
    assert!(TEMP_DIR_MAX_ATTEMPTS == 128);
    assert!(
        classify_temp_dir_attempt(
            false,
            true,
            TEMP_DIR_MAX_ATTEMPTS - 1,
            TEMP_DIR_MAX_ATTEMPTS
        ) == TempDirAttemptAction::Exhausted
    );
}
