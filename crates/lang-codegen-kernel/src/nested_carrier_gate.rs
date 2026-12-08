//! Pure nested sealed-carrier signature, invocation cleanliness, early-drop, and completion gates.
//!
//! Extracted from `crates/lang-codegen/src/ssa/verify/scoped_owning_callable/nested.rs` (SPEC-0671).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Classification enum `NestedSelection` for `nested_carrier_gate`.
pub enum NestedSelection {
    /// Variant `Thin`.
    Thin,
    /// Variant `Incoming`.
    Incoming,
    /// Variant `Local`.
    Local,
}

/// Pure decision predicate `is_nested_carrier_signature`.
#[must_use]
pub const fn is_nested_carrier_signature(
    param_count: usize,
    owner_is_carrier: bool,
    flags_is_bool_list: bool,
    block_count: usize,
) -> bool {
    param_count == 2 && owner_is_carrier && flags_is_bool_list && block_count > 4
}

/// Pure decision predicate `is_nested_invoke_clean`.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub const fn is_nested_invoke_clean(
    has_provider: bool,
    has_element: bool,
    has_incoming: bool,
    has_local: bool,
    has_list: bool,
    has_payload: bool,
    selected: NestedSelection,
    has_thin: bool,
) -> bool {
    !has_provider
        && !has_element
        && !has_incoming
        && !has_local
        && !has_list
        && !has_payload
        && (matches!(selected, NestedSelection::Thin) || !has_thin)
}

/// Pure decision predicate `is_nested_early_drop_allowed`.
#[must_use]
pub const fn is_nested_early_drop_allowed(
    nonempty_false: bool,
    has_local: bool,
    takes_incoming: bool,
    has_outer: bool,
    takes_thin: bool,
    choose_local_false: bool,
    takes_list: bool,
) -> bool {
    ((nonempty_false || has_local) && takes_incoming)
        || (has_outer && takes_thin)
        || (choose_local_false && takes_list)
}

/// Pure decision predicate `is_nested_verify_complete`.
#[must_use]
pub const fn is_nested_verify_complete(
    visited_blocks: usize,
    total_blocks: usize,
    split_count: usize,
    has_thin_outcome: bool,
    has_incoming_outcome: bool,
    has_local_outcome: bool,
) -> bool {
    visited_blocks == total_blocks
        && split_count == 2
        && has_thin_outcome
        && has_incoming_outcome
        && has_local_outcome
}

#[cfg(test)]
#[path = "nested_carrier_gate_tests.rs"]
mod tests;

#[cfg(kani)]
#[path = "nested_carrier_gate_kani.rs"]
mod kani_proofs;
