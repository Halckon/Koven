//! Bounded retry decision kernel for temporary run directory creation.

/// Fixed upper bound on collision retries when creating a unique run directory.
pub const TEMP_DIR_MAX_ATTEMPTS: usize = 128;

/// Action after one `fs::create_dir` attempt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TempDirAttemptAction {
    /// Directory created successfully.
    Created,
    /// Directory already existed and another attempt remains.
    Retry,
    /// Directory already existed on the final allowed attempt.
    Exhausted,
    /// A non-`AlreadyExists` I/O error occurred and must be propagated immediately.
    PropagateError,
}

/// Classifies the outcome of `attempt` (0-indexed) out of `max_attempts`.
#[must_use]
pub const fn classify_temp_dir_attempt(
    ok: bool,
    already_exists: bool,
    attempt: usize,
    max_attempts: usize,
) -> TempDirAttemptAction {
    if ok {
        TempDirAttemptAction::Created
    } else if !already_exists {
        TempDirAttemptAction::PropagateError
    } else if attempt.saturating_add(1) < max_attempts {
        TempDirAttemptAction::Retry
    } else {
        TempDirAttemptAction::Exhausted
    }
}
