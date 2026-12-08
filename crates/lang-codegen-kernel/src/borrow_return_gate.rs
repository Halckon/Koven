//! Pure borrow-return precheck and borrow-call loan-argument verification gates.

/// Precheck verdict for `TerminatorKind::BorrowReturn`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorrowReturnPrecheck {
    /// All prechecks passed; walk parent chain to verify unique origin.
    CheckOriginChain,
    /// Returned loan alias roots do not match the declared borrow-return parameter.
    ReturnTypeMismatch,
    /// Returned loan is inactive.
    LoanInactive,
    /// Returned loan has an active descendant reborrow.
    LoanDependencyActive,
}

/// Checks `BorrowReturn` preconditions in exact priority order.
pub const fn check_borrow_return_precheck(
    roots_match_parameter: bool,
    loan_active: bool,
    has_active_descendant: bool,
) -> BorrowReturnPrecheck {
    if !roots_match_parameter {
        BorrowReturnPrecheck::ReturnTypeMismatch
    } else if !loan_active {
        BorrowReturnPrecheck::LoanInactive
    } else if has_active_descendant {
        BorrowReturnPrecheck::LoanDependencyActive
    } else {
        BorrowReturnPrecheck::CheckOriginChain
    }
}

/// Verdict for checking a loan argument passed to `BorrowCall` / `RangeCall`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallLoanArgVerdict {
    /// Loan argument is active and free of blocking exclusive descendants.
    Valid,
    /// Loan argument is inactive.
    LoanInactive,
    /// Exclusive loan argument has an active descendant.
    LoanDependencyActive,
}

/// Checks a loan argument passed to a borrow-returning or range-returning call.
pub const fn check_call_loan_argument(
    loan_active: bool,
    is_exclusive: bool,
    has_active_descendant: bool,
) -> CallLoanArgVerdict {
    if !loan_active {
        CallLoanArgVerdict::LoanInactive
    } else if is_exclusive && has_active_descendant {
        CallLoanArgVerdict::LoanDependencyActive
    } else {
        CallLoanArgVerdict::Valid
    }
}
