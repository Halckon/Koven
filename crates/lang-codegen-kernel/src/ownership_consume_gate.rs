//! Pure ownership value consumption precedence, linear live-in dominance, and exit loan retention gates.
//!
//! Extracted from `crates/lang-codegen/src/ssa/verify_ownership.rs` (SPEC-0673).

/// Outcome of attempting to consume an SSA value with exact error precedence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsumeValueStatus {
    /// Copyable value; always allowed without mutating ownership state.
    AllowedCopyable,
    /// MoveOnly value was available with no conflicting loan and is consumed.
    ConsumedMoveOnly,
    /// MoveOnly value is not currently available in block state.
    ValueUnavailable,
    /// MoveOnly value is available but has an active conflicting loan.
    OwnerLoanConflict,
}

/// Evaluates `consume_value` with exact error precedence:
/// Copyable -> ValueUnavailable -> OwnerLoanConflict -> ConsumedMoveOnly.
#[must_use]
pub const fn check_consume_value(
    is_move_only: bool,
    value_available: bool,
    has_conflicting_loan: bool,
) -> ConsumeValueStatus {
    if !is_move_only {
        return ConsumeValueStatus::AllowedCopyable;
    }
    if !value_available {
        return ConsumeValueStatus::ValueUnavailable;
    }
    if has_conflicting_loan {
        return ConsumeValueStatus::OwnerLoanConflict;
    }
    ConsumeValueStatus::ConsumedMoveOnly
}

/// Whether using an entity constitutes a hidden linear live-in across block boundaries.
#[must_use]
pub const fn is_hidden_linear_live_in(
    is_linear_entity: bool,
    is_entry_loan_param: bool,
    def_block_eq_use_block: bool,
) -> bool {
    is_linear_entity && !is_entry_loan_param && !def_block_eq_use_block
}

/// Whether an active loan must be retained at normal exit (`release_borrow_parameters`).
#[must_use]
pub const fn should_retain_loan_at_exit(
    is_derived_reborrow: bool,
    rooted_in_entry_loan_param: bool,
) -> bool {
    is_derived_reborrow || !rooted_in_entry_loan_param
}

#[cfg(test)]
#[path = "ownership_consume_gate_tests.rs"]
mod tests;

#[cfg(kani)]
#[path = "ownership_consume_gate_kani.rs"]
mod kani_proofs;
