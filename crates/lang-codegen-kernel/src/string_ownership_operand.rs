//! Pure operand availability and loan-conflict checks for String ownership operations.

/// Verdict for a String view operand (`EntityId::Value` or `EntityId::Loan`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringViewVerdict {
    /// Operand is available and free of conflicting exclusive loans.
    Valid,
    /// Value operand is unavailable (already moved/uninitialized).
    ValueUnavailable,
    /// Value operand has an active exclusive loan conflict.
    OwnerLoanConflict,
    /// Loan operand is inactive.
    LoanInactive,
}

/// Checks an `EntityId::Value` String view operand.
pub const fn check_string_value_operand(
    value_available: bool,
    has_exclusive_loan: bool,
) -> StringViewVerdict {
    if !value_available {
        StringViewVerdict::ValueUnavailable
    } else if has_exclusive_loan {
        StringViewVerdict::OwnerLoanConflict
    } else {
        StringViewVerdict::Valid
    }
}

/// Checks an `EntityId::Loan` String view operand.
pub const fn check_string_loan_operand(loan_active: bool) -> StringViewVerdict {
    if loan_active {
        StringViewVerdict::Valid
    } else {
        StringViewVerdict::LoanInactive
    }
}
