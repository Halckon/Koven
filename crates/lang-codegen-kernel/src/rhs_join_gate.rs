//! Pure RHS local-ownership join signature, 4-block diamond topology, and done-block terminal gates.
//!
//! Extracted from `crates/lang-codegen/src/ssa/verify/scoped_owning_callable/rhs.rs` (SPEC-0672).

/// Pure decision predicate `is_rhs_join_signature`.
#[must_use]
pub const fn is_rhs_join_signature(
    param_count: usize,
    block_count: usize,
    first_is_int_list: bool,
    second_is_carrier_value: bool,
    third_is_shared_bool_loan: bool,
) -> bool {
    param_count == 3
        && block_count == 4
        && first_is_int_list
        && second_is_carrier_value
        && third_is_shared_bool_loan
}

/// Pure decision predicate `is_rhs_diamond_topology`.
#[must_use]
pub const fn is_rhs_diamond_topology(
    local_target_eq_incoming_target: bool,
    distinct_four_blocks: bool,
    local_arm_carrier_count: usize,
    incoming_arm_carrier_count: usize,
    done_carrier_count: usize,
) -> bool {
    local_target_eq_incoming_target
        && distinct_four_blocks
        && local_arm_carrier_count == 1
        && incoming_arm_carrier_count == 1
        && done_carrier_count == 1
}

/// Pure decision predicate `is_rhs_done_terminal_valid`.
#[must_use]
pub const fn is_rhs_done_terminal_valid(
    invoke_matches_selected: bool,
    invoke_args_empty: bool,
    invoke_results_empty: bool,
    drop_matches_selected: bool,
    drop_results_empty: bool,
    no_abort: bool,
    return_empty: bool,
) -> bool {
    invoke_matches_selected
        && invoke_args_empty
        && invoke_results_empty
        && drop_matches_selected
        && drop_results_empty
        && no_abort
        && return_empty
}

#[cfg(test)]
#[path = "rhs_join_gate_tests.rs"]
mod tests;

#[cfg(kani)]
#[path = "rhs_join_gate_kani.rs"]
mod kani_proofs;
