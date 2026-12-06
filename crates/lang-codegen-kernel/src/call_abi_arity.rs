//! Call-site ABI boundary arity, result-role, and borrow-source validation kernel.

/// Expected callee result ABI category.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CalleeResultShape {
    /// Callee returns no value (`Unit` / void).
    Void,
    /// Callee returns a single direct SSA value.
    Value,
    /// Callee returns a borrowed address (`LoanAddress`).
    BorrowAddress,
    /// Callee returns a range carrier.
    RangeCarrier,
}

/// Outcome of validating a direct call's result binding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DirectResultBindingCheck {
    /// Void callee matched zero call results.
    OkVoid,
    /// Single-value callee matched one call result.
    OkValue,
    /// Direct call provided two or more results.
    MultipleResults,
    /// Call result count or role did not match callee ABI.
    ResultRoleMismatch,
}

/// Validates a direct call's result vector against the callee's ABI result shape.
#[must_use]
pub const fn check_direct_result_binding(
    callee_result: CalleeResultShape,
    result_count: usize,
) -> DirectResultBindingCheck {
    if result_count >= 2 {
        DirectResultBindingCheck::MultipleResults
    } else {
        match (callee_result, result_count) {
            (CalleeResultShape::Void, 0) => DirectResultBindingCheck::OkVoid,
            (CalleeResultShape::Value, 1) => DirectResultBindingCheck::OkValue,
            _ => DirectResultBindingCheck::ResultRoleMismatch,
        }
    }
}

/// Returns `true` iff a borrow/range call's `source_parameter` slot is in bounds,
/// holds a `LoanAddress` parameter, and receives the expected `LoanId`.
#[must_use]
pub const fn is_valid_borrow_source_slot(
    source_parameter: usize,
    param_count: usize,
    param_is_loan_address: bool,
    arg_matches_source_loan: bool,
) -> bool {
    source_parameter < param_count && param_is_loan_address && arg_matches_source_loan
}

/// Returns `true` iff caller argument count matches callee parameter count.
#[must_use]
pub const fn check_call_arity(param_count: usize, arg_count: usize) -> bool {
    param_count == arg_count
}
