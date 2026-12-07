//! Pure SSA function header, normal return terminator, and non-null edge proof-closure gates.
//!
//! Extracted from `crates/lang-codegen/src/ssa/verify.rs` (SPEC-0668).

/// Pure decision predicate `is_valid_instance_receiver`.
#[must_use]
pub const fn is_valid_instance_receiver(
    receiver_is_place: bool,
    first_param_matches_receiver: bool,
) -> bool {
    !receiver_is_place && first_param_matches_receiver
}

/// Pure decision predicate `is_valid_never_returns_header`.
#[must_use]
pub const fn is_valid_never_returns_header(
    never_returns: bool,
    return_type_count: usize,
    has_borrow_return: bool,
    has_carrier_return: bool,
) -> bool {
    !never_returns || (return_type_count == 0 && !has_borrow_return && !has_carrier_return)
}

/// Pure decision predicate `is_valid_normal_return_terminator`.
#[must_use]
pub const fn is_valid_normal_return_terminator(
    has_borrow_return: bool,
    never_returns: bool,
    actual_values: usize,
    expected_returns: usize,
) -> bool {
    !has_borrow_return && !never_returns && actual_values == expected_returns
}

/// Pure decision predicate `is_valid_non_null_edge_arity`.
#[must_use]
pub const fn is_valid_non_null_edge_arity(
    target_param_count: usize,
    edge_arg_count: usize,
) -> bool {
    match edge_arg_count.checked_add(1) {
        Some(expected) => target_param_count == expected,
        None => false,
    }
}

/// Pure decision predicate `is_proof_closed_non_null_edge`.
#[must_use]
pub const fn is_proof_closed_non_null_edge(
    has_unique_source: bool,
    target_is_entry: bool,
    view_matches: bool,
    source_matches: bool,
) -> bool {
    if has_unique_source && target_is_entry {
        return false;
    }
    view_matches && (!has_unique_source || source_matches)
}

#[cfg(test)]
#[path = "function_header_gate_tests.rs"]
mod tests;

#[cfg(kani)]
#[path = "function_header_gate_kani.rs"]
mod kani_proofs;
