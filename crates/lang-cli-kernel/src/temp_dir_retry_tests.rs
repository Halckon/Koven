use crate::temp_dir_retry::{
    TEMP_DIR_MAX_ATTEMPTS, TempDirAttemptAction, classify_temp_dir_attempt,
};

#[test]
fn temp_dir_attempt_decisions() {
    assert_eq!(TEMP_DIR_MAX_ATTEMPTS, 128);
    assert_eq!(
        classify_temp_dir_attempt(true, false, 0, 128),
        TempDirAttemptAction::Created
    );
    assert_eq!(
        classify_temp_dir_attempt(false, false, 0, 128),
        TempDirAttemptAction::PropagateError
    );
    assert_eq!(
        classify_temp_dir_attempt(false, true, 0, 128),
        TempDirAttemptAction::Retry
    );
    assert_eq!(
        classify_temp_dir_attempt(false, true, 127, 128),
        TempDirAttemptAction::Exhausted
    );
}
