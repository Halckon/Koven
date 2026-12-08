//! Pure provider-lifetime map-cursor lease, entry-availability, and fixed-point budget gates.
//!
//! Extracted from `crates/lang-codegen/src/ssa/verify_ownership/aliases/provider_lifetime.rs` (SPEC-0669).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Classification enum `MapLeaseStatus` for `provider_lease_gate`.
pub enum MapLeaseStatus {
    /// Variant `Ok`.
    Ok,
    /// Variant `SourceLoanInactive`.
    SourceLoanInactive,
    /// Variant `MissingCursor`.
    MissingCursor,
    /// Variant `CursorLeaseMismatch`.
    CursorLeaseMismatch,
}

/// Pure decision predicate `check_map_lease_access`.
#[must_use]
pub const fn check_map_lease_access(
    source_live: bool,
    has_cursor: bool,
    cursor_present: bool,
    cursor_live: bool,
    lineage_matches: bool,
) -> MapLeaseStatus {
    if !source_live {
        return MapLeaseStatus::SourceLoanInactive;
    }
    if has_cursor {
        if !cursor_present {
            return MapLeaseStatus::MissingCursor;
        }
        if !cursor_live || !lineage_matches {
            return MapLeaseStatus::CursorLeaseMismatch;
        }
    }
    MapLeaseStatus::Ok
}

/// Pure decision predicate `entry_definition_available`.
#[must_use]
pub const fn entry_definition_available(
    is_block_param: bool,
    defining_block_eq_current: bool,
    dominator_contains_def: bool,
) -> bool {
    if !is_block_param && defining_block_eq_current {
        return false;
    }
    dominator_contains_def
}

/// Pure decision predicate `provider_fixed_point_budget`.
#[must_use]
pub const fn provider_fixed_point_budget(block_count: usize) -> usize {
    let scaled = block_count.saturating_mul(256);
    if scaled < 256 { 256 } else { scaled }
}

/// Pure decision predicate `budget_exceeded`.
#[must_use]
pub const fn budget_exceeded(visited_count: usize, block_count: usize) -> bool {
    visited_count > provider_fixed_point_budget(block_count)
}

#[cfg(test)]
#[path = "provider_lease_gate_tests.rs"]
mod tests;

#[cfg(kani)]
#[path = "provider_lease_gate_kani.rs"]
mod kani_proofs;
