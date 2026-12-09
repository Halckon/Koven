//! Compiler-internal `deinit` signature and entry-parameter verification gate kernel.

/// Validates the structural signature contract for `deinit` declaration (`set_deinit`):
/// - `owner` must be a user `HeapOwner` (the caller excludes the intrinsic `Box` owner)
/// - `function.receiver` must be a shared loan targeting `owner`
/// - `function.return_types` must be empty (`return_count == 0`)
/// - `function.never_returns` must be `false`
#[must_use]
pub const fn is_valid_deinit_signature(
    is_heap_owner: bool,
    receiver_is_shared_loan_to_owner: bool,
    return_count: usize,
    never_returns: bool,
) -> bool {
    is_heap_owner && receiver_is_shared_loan_to_owner && return_count == 0 && !never_returns
}

/// Validates the full module-level `deinit` contract including entry block parameter match.
#[must_use]
pub const fn is_valid_deinit_contract(
    is_heap_owner: bool,
    receiver_is_shared_loan_to_owner: bool,
    return_count: usize,
    never_returns: bool,
    entry_param_matches_receiver: bool,
) -> bool {
    is_valid_deinit_signature(
        is_heap_owner,
        receiver_is_shared_loan_to_owner,
        return_count,
        never_returns,
    ) && entry_param_matches_receiver
}
