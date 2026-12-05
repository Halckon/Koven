//! Bounded retry decision kernel for private build staging reservation.

/// Fixed upper bound on collision retries when creating a `.kovenc-stage-*` directory.
pub const STAGE_RESERVE_MAX_ATTEMPTS: usize = 128;

/// Decision after one `DirBuilder::create` staging attempt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StageReserveAction {
    /// Staging directory was created and owned by this run.
    Created,
    /// Staging path collided (`AlreadyExists`) and another attempt remains.
    Retry,
    /// Staging path collided on the final allowed attempt.
    Exhausted,
    /// A non-`AlreadyExists` I/O error occurred and must be propagated immediately.
    PropagateError,
}

/// Classifies the outcome of `attempt` (0-indexed) out of `max_attempts`.
#[must_use]
pub const fn classify_stage_reserve_attempt(
    ok: bool,
    already_exists: bool,
    attempt: usize,
    max_attempts: usize,
) -> StageReserveAction {
    if ok {
        StageReserveAction::Created
    } else if !already_exists {
        StageReserveAction::PropagateError
    } else if attempt.saturating_add(1) < max_attempts {
        StageReserveAction::Retry
    } else {
        StageReserveAction::Exhausted
    }
}
