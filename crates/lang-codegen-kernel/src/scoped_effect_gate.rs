//! Pure structural and certification gates for scoped owning callable effect verification.

/// Returns `true` iff a function has a single block with a clean `Return` of zero values.
#[allow(clippy::too_many_arguments)]
pub const fn is_single_unit_exit_header(
    block_count: usize,
    never_returns: bool,
    has_receiver: bool,
    return_types_empty: bool,
    has_borrow_return: bool,
    has_carrier_return: bool,
    has_abort: bool,
    return_values_empty: bool,
) -> bool {
    block_count == 1
        && !never_returns
        && !has_receiver
        && return_types_empty
        && !has_borrow_return
        && !has_carrier_return
        && !has_abort
        && return_values_empty
}

/// Returns `true` iff topological traversal visited every block in the CFG.
pub const fn is_acyclic_visit_complete(visited_blocks: usize, total_blocks: usize) -> bool {
    visited_blocks == total_blocks
}

/// Returns `true` iff a finite owned-list thunk invoked its reader and closed all loans.
pub const fn is_finite_list_thunk_complete(called: bool, open_loans_empty: bool) -> bool {
    called && open_loans_empty
}

/// Returns `true` iff at least one scoped pack was certified in the module.
pub const fn is_source_packs_certified(found_any_pack: bool) -> bool {
    found_any_pack
}
