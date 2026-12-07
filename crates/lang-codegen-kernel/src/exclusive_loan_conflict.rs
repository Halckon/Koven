//! Pure exclusive place-loan conflict, nullable-loan branch precedence, and terminator writeback gates.
//!
//! Extracted from `crates/lang-codegen/src/ssa/verify_ownership.rs` (SPEC-0674).

/// Outcome of validating a `TerminatorKind::NullableLoanBranch` source loan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NullableLoanBranchStatus {
    /// Source loan is active and not suspended.
    Ok,
    /// Source loan is not active in block state.
    LoanInactive,
    /// Source loan is active but its root is suspended by an active reborrow.
    SuspendedRootUse,
}

/// Whether an active loan conflicts with reading a place (`has_exclusive_loan`).
#[must_use]
pub const fn place_exclusive_loan_conflicts(
    is_exclusive: bool,
    aliases_overlap: bool,
    disjoint_elements: bool,
    same_origin_or_exact_ancestor: bool,
) -> bool {
    is_exclusive && aliases_overlap && !disjoint_elements && !same_origin_or_exact_ancestor
}

/// Validates `NullableLoanBranch` source loan with exact precedence: `LoanInactive` before `SuspendedRootUse`.
#[must_use]
pub const fn check_nullable_loan_branch(
    loan_active: bool,
    has_suspended_root_use: bool,
) -> NullableLoanBranchStatus {
    if !loan_active {
        NullableLoanBranchStatus::LoanInactive
    } else if has_suspended_root_use {
        NullableLoanBranchStatus::SuspendedRootUse
    } else {
        NullableLoanBranchStatus::Ok
    }
}

/// Whether a block terminator must reject pending `inout_writebacks` (all terminators except Abort/Unreachable).
#[must_use]
pub const fn terminator_checks_pending_writebacks(is_abort: bool, is_unreachable: bool) -> bool {
    !is_abort && !is_unreachable
}

#[cfg(test)]
#[path = "exclusive_loan_conflict_tests.rs"]
mod tests;

#[cfg(kani)]
#[path = "exclusive_loan_conflict_kani.rs"]
mod kani_proofs;
