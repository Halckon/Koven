//! Shared zero-allocation pure kernels for diagnostic code parsing (`Ldddd`),
//! sorted-catalog duplicate detection, single-line text validation, and deterministic
//! severity/detail ordering ranks (`SPEC-0533`).

use super::Severity;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TextValidation {
    Valid,
    Empty,
    Multiline,
}

pub(super) const fn parse_code_bytes(bytes: &[u8]) -> Option<u16> {
    if bytes.len() != 5 || bytes[0] != b'L' {
        return None;
    }
    let d0 = bytes[1];
    let d1 = bytes[2];
    let d2 = bytes[3];
    let d3 = bytes[4];
    if !(d0.is_ascii_digit() && d1.is_ascii_digit() && d2.is_ascii_digit() && d3.is_ascii_digit()) {
        return None;
    }
    Some(
        (d0 - b'0') as u16 * 1000
            + (d1 - b'0') as u16 * 100
            + (d2 - b'0') as u16 * 10
            + (d3 - b'0') as u16,
    )
}

pub(super) fn validate_text_bytes(bytes: &[u8]) -> TextValidation {
    if bytes.is_empty() {
        return TextValidation::Empty;
    }
    if bytes.contains(&b'\r') || bytes.contains(&b'\n') {
        return TextValidation::Multiline;
    }
    TextValidation::Valid
}

pub(super) fn first_duplicate_in_sorted(sorted: &[u16]) -> Option<u16> {
    let mut i = 1usize;
    while i < sorted.len() {
        if sorted[i - 1] == sorted[i] {
            return Some(sorted[i]);
        }
        i += 1;
    }
    None
}

pub(super) const fn severity_sort_rank(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
    }
}
