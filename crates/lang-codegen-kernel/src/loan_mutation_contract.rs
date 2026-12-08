//! Pure `LoanMutate` / `LoanReplace` ownership disjointness, `SharedReborrow` niche, and `Consume`/`Drop` contracts.
//!
//! Extracted from `crates/lang-codegen/src/ssa/verify_operation.rs` (SPEC-0678).

/// Ownership classification of the target type of a loan write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoanWriteOwnership {
    /// Copyable target (admitted only by `LoanMutate`).
    Copyable,
    /// MoveOnly target (admitted only by `LoanReplace`).
    MoveOnly,
    /// Non-value / unknown ownership (rejected by both).
    Other,
}

/// Pure contract for `Operation::LoanMutate`.
#[must_use]
pub const fn loan_mutate_contract_holds(
    results_empty: bool,
    is_exclusive_loan: bool,
    value_matches_target: bool,
    is_first_class: bool,
    ownership: LoanWriteOwnership,
) -> bool {
    results_empty
        && is_exclusive_loan
        && value_matches_target
        && is_first_class
        && matches!(ownership, LoanWriteOwnership::Copyable)
}

/// Pure contract for `Operation::LoanReplace`.
#[must_use]
pub const fn loan_replace_contract_holds(
    results_empty: bool,
    is_exclusive_loan: bool,
    value_matches_target: bool,
    is_first_class: bool,
    ownership: LoanWriteOwnership,
) -> bool {
    results_empty
        && is_exclusive_loan
        && value_matches_target
        && is_first_class
        && matches!(ownership, LoanWriteOwnership::MoveOnly)
}

/// Pure target-type compatibility gate for `Operation::SharedReborrow`.
#[must_use]
pub const fn shared_reborrow_target_allowed(
    types_equal: bool,
    source_is_string_owner: bool,
    dest_is_niche_nullable_of_source: bool,
) -> bool {
    types_equal || (source_is_string_owner && dest_is_niche_nullable_of_source)
}

/// Pure contract for `Operation::Consume` and `Operation::Drop`.
#[must_use]
pub const fn consume_or_drop_contract_holds(
    results_empty: bool,
    owner_is_range_view: bool,
) -> bool {
    results_empty && !owner_is_range_view
}

#[cfg(test)]
#[path = "loan_mutation_contract_tests.rs"]
mod tests;

#[cfg(kani)]
#[path = "loan_mutation_contract_kani.rs"]
mod kani_proofs;
