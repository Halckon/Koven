//! macOS `.dSYM` debug bundle validation and suffix length kernel.

/// Byte length of the `".dSYM"` suffix appended to a macOS executable path.
pub const DSYM_SUFFIX_LEN: usize = 5;

/// Returns `true` iff a debug bundle directory entry exists and is a directory.
#[must_use]
pub const fn is_valid_bundle_dir(exists: bool, is_dir: bool) -> bool {
    exists && is_dir
}

/// Returns `true` iff a debug bundle file entry exists, is a regular file, and is nonempty.
#[must_use]
pub const fn is_valid_bundle_file(exists: bool, is_file: bool, byte_len: u64) -> bool {
    exists && is_file && byte_len > 0
}

/// Returns the byte length of `<output>.dSYM` (`base_len + 5`, saturating on overflow).
#[must_use]
pub const fn debug_bundle_path_len(base_len: usize) -> usize {
    base_len.saturating_add(DSYM_SUFFIX_LEN)
}
