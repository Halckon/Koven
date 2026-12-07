//! Pure SSA integer bit-width fitting, bitwise width, and Koven `Int` width predicates.
//!
//! Extracted from `crates/lang-codegen/src/ssa/verify_operation.rs` (SPEC-0676).

/// Whether `value` fits in a `bits`-wide signed or unsigned two's-complement integer (`1..=128`).
#[must_use]
pub const fn integer_fits_width(value: i128, bits: u16, signed: bool) -> bool {
    if bits < 1 || bits > 128 {
        return false;
    }
    if signed {
        if bits == 128 {
            true
        } else {
            let limit = 1_i128 << (bits - 1);
            value >= -limit && value < limit
        }
    } else if value < 0 {
        false
    } else if bits >= 127 {
        true
    } else {
        value < (1_i128 << bits)
    }
}

/// Whether an integer bit-width supports SSA bitwise operations (`8 | 16 | 32 | 64`).
#[must_use]
pub const fn is_bitwise_integer_width(bits: u16) -> bool {
    matches!(bits, 8 | 16 | 32 | 64)
}

/// Whether `(bits, signed)` is the canonical Koven `Int` (`32`-bit signed).
#[must_use]
pub const fn is_koven_int_width(bits: u16, signed: bool) -> bool {
    bits == 32 && signed
}

#[cfg(test)]
#[path = "integer_fits_bound_tests.rs"]
mod tests;

#[cfg(kani)]
#[path = "integer_fits_bound_kani.rs"]
mod kani_proofs;
