//! Single-file package segment vs path component matching kernel.

/// Returns `true` iff the trailing path component is a normal component
/// whose OS-string matches the expected package segment name.
#[must_use]
pub const fn matches_package_component(is_normal: bool, equals_segment: bool) -> bool {
    is_normal && equals_segment
}

/// Returns the total number of logical path segments (`1` filename + `package_segments`).
#[must_use]
pub const fn logical_path_segment_count(package_segments: usize) -> usize {
    package_segments.saturating_add(1)
}
