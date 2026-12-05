//! Target-dependent storage layout alignment and checked field accumulation kernel.

/// Failure classification for target layout alignment and size arithmetic.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LayoutStepFailure {
    /// Alignment was zero.
    ZeroAlignment,
    /// Intermediate `u128` addition or alignment overflowed.
    ArithmeticOverflow,
    /// Computed size exceeded target pointer-addressable maximum.
    ExceedsTarget {
        /// The computed value that exceeded `maximum`.
        value: u128,
        /// The target maximum value.
        maximum: u128,
    },
}

/// Aligns `value` up to the next multiple of `alignment`, returning `None` if `alignment == 0`
/// or if addition overflows `u128`.
#[must_use]
pub const fn align_up_u128(value: u128, alignment: u128) -> Option<u128> {
    if alignment == 0 {
        return None;
    }
    let remainder = value % alignment;
    if remainder == 0 {
        Some(value)
    } else {
        value.checked_add(alignment - remainder)
    }
}

/// Returns the maximum unsigned integer representable in `bits` bits (clamped at `u128::MAX`).
#[must_use]
pub const fn unsigned_max_u128(bits: u32) -> u128 {
    match bits {
        0 => 0,
        1..=127 => (1_u128 << bits) - 1,
        _ => u128::MAX,
    }
}

/// Advances a record layout `(size, max_align)` by one field `(field_size, field_align)`
/// under `target_max`.
pub const fn step_record_field(
    size: u128,
    max_align: u128,
    field_size: u128,
    field_align: u128,
    target_max: u128,
) -> Result<(u128, u128), LayoutStepFailure> {
    if field_align == 0 {
        return Err(LayoutStepFailure::ZeroAlignment);
    }
    let Some(aligned) = align_up_u128(size, field_align) else {
        return Err(LayoutStepFailure::ArithmeticOverflow);
    };
    let Some(next_size) = aligned.checked_add(field_size) else {
        return Err(LayoutStepFailure::ArithmeticOverflow);
    };
    if next_size > target_max {
        return Err(LayoutStepFailure::ExceedsTarget {
            value: next_size,
            maximum: target_max,
        });
    }
    let next_align = if max_align >= field_align {
        max_align
    } else {
        field_align
    };
    Ok((next_size, next_align))
}
