//! Symmetric physical source-root overlap predicate for project discovery.

/// Returns `true` iff either canonical root path is a prefix of the other.
#[must_use]
pub const fn physical_roots_overlap(
    left_starts_with_right: bool,
    right_starts_with_left: bool,
) -> bool {
    left_starts_with_right || right_starts_with_left
}
