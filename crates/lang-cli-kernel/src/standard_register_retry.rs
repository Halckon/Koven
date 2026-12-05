//! Bounded duplicate-name retry kernel for standard source registration.

/// Total registration attempts (initial name plus `1..=existing` suffixes).
/// By pigeonhole principle, `existing` occupied names cannot block all `existing + 1` attempts.
#[must_use]
pub const fn standard_register_max_attempts(existing: usize) -> usize {
    existing.saturating_add(1)
}

/// Returns `true` iff registration should try `suffix` (`1..=existing`) after a duplicate error.
#[must_use]
pub const fn should_retry_standard_register(
    is_duplicate_error: bool,
    suffix: usize,
    existing: usize,
) -> bool {
    is_duplicate_error && suffix >= 1 && suffix <= existing
}
