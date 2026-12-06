//! Project `.ko` output re-entry into next source discovery guard kernel.

/// Returns `true` iff a protected output has `.ko` extension and its canonical
/// parent directory falls inside any project source root.
#[must_use]
pub const fn ko_output_enters_source_discovery(
    is_ko_extension: bool,
    parent_inside_any_root: bool,
) -> bool {
    is_ko_extension && parent_inside_any_root
}

/// Returns `true` iff a `.ko` extension byte slice matches `"ko"` exactly.
#[must_use]
pub const fn is_ko_extension_bytes(ext: &[u8]) -> bool {
    matches!(ext, b"ko")
}
