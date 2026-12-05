//! Dot-separated project entry selector structural validation kernel.

/// Returns `true` iff a split selector has at least one segment and every
/// segment passed identifier validation.
#[must_use]
pub const fn is_valid_selector_shape(segment_count: usize, all_segments_valid: bool) -> bool {
    segment_count >= 1 && all_segments_valid
}
