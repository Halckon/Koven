//! Pure scratch-buffer bounds and digit-count invariants for LLVM decimal formatting.

/// Maximum base-10 digit count of any unsigned 64-bit integer (`u64::MAX` has 20 digits).
pub const DECIMAL_I64_MAX_DIGITS: u32 = 20;

/// Maximum base-10 digit count of any signed 64-bit integer magnitude (`i64::MIN` has 19 digits).
pub const DECIMAL_SIGNED_I64_MAX_DIGITS: u32 = 19;

/// Scratch buffer byte capacity used by `llvm::decimal::format_into` (20 digits + 1 sign).
pub const DECIMAL_BUFFER_BYTES: u32 = 21;

/// Returns the required buffer bytes for `max_digits` and an optional leading `'-'` sign.
pub const fn required_decimal_buffer_bytes(max_digits: u32, signed: bool) -> u32 {
    max_digits + if signed { 1 } else { 0 }
}

/// Returns the suffix byte length `buffer_bytes - start_slot` when `start_slot <= buffer_bytes`.
pub const fn decimal_suffix_length(buffer_bytes: u32, start_slot: u32) -> Option<u32> {
    if start_slot <= buffer_bytes {
        Some(buffer_bytes - start_slot)
    } else {
        None
    }
}

/// Returns the exact base-10 digit count (`1..=20`) of an unsigned 64-bit magnitude without division.
pub const fn decimal_digit_count_u64(value: u64) -> u32 {
    if value >= 10_000_000_000_000_000_000 {
        20
    } else if value >= 1_000_000_000_000_000_000 {
        19
    } else if value >= 100_000_000_000_000_000 {
        18
    } else if value >= 10_000_000_000_000_000 {
        17
    } else if value >= 1_000_000_000_000_000 {
        16
    } else if value >= 100_000_000_000_000 {
        15
    } else if value >= 10_000_000_000_000 {
        14
    } else if value >= 1_000_000_000_000 {
        13
    } else if value >= 100_000_000_000 {
        12
    } else if value >= 10_000_000_000 {
        11
    } else if value >= 1_000_000_000 {
        10
    } else if value >= 100_000_000 {
        9
    } else if value >= 10_000_000 {
        8
    } else if value >= 1_000_000 {
        7
    } else if value >= 100_000 {
        6
    } else if value >= 10_000 {
        5
    } else if value >= 1_000 {
        4
    } else if value >= 100 {
        3
    } else if value >= 10 {
        2
    } else {
        1
    }
}
