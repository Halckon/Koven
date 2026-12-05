//! Empty parent directory fallback (`"."`) kernel for `lang-cli`.

/// Default current-directory marker used when a relative path has an empty parent.
pub const CURRENT_DIR_DOT: &[u8] = b".";

/// Returns `true` iff an empty parent/inferred-root byte slice must fall back to `"."`.
#[must_use]
pub const fn should_fallback_to_dot(raw_len: usize) -> bool {
    raw_len == 0
}

/// Returns `CURRENT_DIR_DOT` when `raw` is empty, otherwise `raw` unchanged.
#[must_use]
pub const fn effective_dir_bytes(raw: &[u8]) -> &[u8] {
    if should_fallback_to_dot(raw.len()) {
        CURRENT_DIR_DOT
    } else {
        raw
    }
}

/// Resulting byte length after applying the `"."` fallback.
#[must_use]
pub const fn effective_dir_len(raw_len: usize) -> usize {
    if should_fallback_to_dot(raw_len) {
        1
    } else {
        raw_len
    }
}
