//! Source-root path segment metadata validation for `lang-cli` project discovery.

/// Outcome of inspecting one path segment along a declared project source root.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RootSegmentCheck {
    /// The segment does not exist on disk (`NotFound`).
    Missing,
    /// The segment is a symbolic link and must be rejected.
    Symlink,
    /// The segment exists and is not a symlink, but is not a directory.
    NotDirectory,
    /// The segment is an ordinary directory and traversal may continue.
    Ok,
}

/// Classifies one source-root segment with precedence:
/// `Missing` > `Symlink` > `NotDirectory` > `Ok`.
#[must_use]
pub const fn classify_root_segment_metadata(
    exists: bool,
    is_symlink: bool,
    is_dir: bool,
) -> RootSegmentCheck {
    if !exists {
        RootSegmentCheck::Missing
    } else if is_symlink {
        RootSegmentCheck::Symlink
    } else if !is_dir {
        RootSegmentCheck::NotDirectory
    } else {
        RootSegmentCheck::Ok
    }
}
