//! Pure backend explicit C string boundary helpers (ADR-0055 J22 Rule #4).
//!
//! Strictly `#[cfg(test)]`: models explicit UTF-8 <-> NUL-terminated C string conversion
//! without exposing implicit conversions or altering V1 `String` / frontend contracts.

use std::str;

/// Validation failure when explicitly converting between UTF-8 and NUL-terminated C strings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CImportCStringError {
    /// Outgoing UTF-8 string contains an interior `\0` byte that would truncate in C APIs.
    InteriorNul { byte_index: usize },
    /// Incoming C string pointer is `NULL`.
    NullPointer,
    /// Incoming C buffer contains no terminating `\0` within `max_len` bytes.
    Unterminated { max_len: usize },
    /// Incoming NUL-terminated byte sequence is not valid UTF-8.
    InvalidUtf8 { valid_up_to: usize },
}

/// Explicitly converts a Koven UTF-8 `&str` into an owned NUL-terminated byte buffer.
///
/// Rejects interior `\0` bytes instead of silently truncating at the first NUL.
pub(crate) fn encode_explicit_c_string(input: &str) -> Result<Vec<u8>, CImportCStringError> {
    if let Some(byte_index) = input.as_bytes().iter().position(|&b| b == 0) {
        return Err(CImportCStringError::InteriorNul { byte_index });
    }
    let mut out = Vec::with_capacity(input.len() + 1);
    out.extend_from_slice(input.as_bytes());
    out.push(0);
    Ok(out)
}

/// Explicitly decodes a bounded, borrowed NUL-terminated C byte buffer into UTF-8.
///
/// Never reads past `max_len` bytes and rejects `NULL`, missing NUL, or invalid UTF-8.
pub(crate) fn decode_explicit_c_string(
    bytes: Option<&[u8]>,
    max_len: usize,
) -> Result<&str, CImportCStringError> {
    let Some(buf) = bytes else {
        return Err(CImportCStringError::NullPointer);
    };
    let search_len = buf.len().min(max_len);
    let Some(nul_pos) = buf[..search_len].iter().position(|&b| b == 0) else {
        return Err(CImportCStringError::Unterminated { max_len });
    };
    str::from_utf8(&buf[..nul_pos]).map_err(|err| CImportCStringError::InvalidUtf8 {
        valid_up_to: err.valid_up_to(),
    })
}
