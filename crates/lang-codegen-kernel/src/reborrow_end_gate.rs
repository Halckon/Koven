//! Pure loan-end priority verdict and unique-origin equivalence gate.

/// Priority verdict when ending an active loan or range source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoanEndVerdict {
    /// Loan can be cleanly ended.
    Ended,
    /// A live range descriptor or closure owner still holds this loan.
    OwnerLoanConflict,
    /// An active descendant reborrow still depends on this loan.
    LoanDependencyActive,
    /// The loan is not active in the current block state.
    LoanInactive,
}

/// Decides the exact priority verdict for ending a loan.
pub const fn check_loan_end(
    has_live_holder: bool,
    has_active_descendant: bool,
    loan_was_active: bool,
) -> LoanEndVerdict {
    if has_live_holder {
        LoanEndVerdict::OwnerLoanConflict
    } else if has_active_descendant {
        LoanEndVerdict::LoanDependencyActive
    } else if !loan_was_active {
        LoanEndVerdict::LoanInactive
    } else {
        LoanEndVerdict::Ended
    }
}

/// Returns true iff two loans are identical or share the same unique flow origin.
pub const fn same_unique_origin(
    left: usize,
    right: usize,
    left_unique: Option<usize>,
    right_unique: Option<usize>,
) -> bool {
    if left == right {
        return true;
    }
    match (left_unique, right_unique) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}
