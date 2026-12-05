//! Tagged-union backing storage array unit count calculation kernel.

/// Clamps storage unit size to at least 1 byte to avoid division by zero.
#[must_use]
pub const fn effective_unit_size(unit_size: u64) -> u64 {
    if unit_size == 0 { 1 } else { unit_size }
}

/// Computes the minimum number of `unit_size`-byte storage units needed to hold
/// `maximum_size` bytes, returning `None` if the unit count exceeds `u32::MAX`.
#[must_use]
pub fn compute_tagged_storage_units(maximum_size: u64, unit_size: u64) -> Option<u32> {
    let eff = effective_unit_size(unit_size);
    let units = maximum_size.div_ceil(eff);
    u32::try_from(units).ok()
}
