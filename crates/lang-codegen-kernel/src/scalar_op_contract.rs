//! Pure scalar, floating-point, comparison, and checked-arithmetic operation contracts.
//!
//! Extracted from `crates/lang-codegen/src/ssa/verify_operation/scalar.rs` (SPEC-0664).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Classification enum `FloatOpKind` for `scalar_op_contract`.
pub enum FloatOpKind {
    /// Variant `Negate`.
    Negate,
    /// Variant `Binary`.
    Binary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Classification enum `ScalarComparisonKind` for `scalar_op_contract`.
pub enum ScalarComparisonKind {
    /// Variant `Equality`.
    Equality,
    /// Variant `Ordering`.
    Ordering,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Classification enum `BinaryOpKind` for `scalar_op_contract`.
pub enum BinaryOpKind {
    /// Variant `Arithmetic`.
    Arithmetic,
    /// Variant `Equal`.
    Equal,
    /// Variant `LessThan`.
    LessThan,
}

/// Pure decision predicate `float_contract_holds`.
#[must_use]
pub const fn float_contract_holds(
    op: FloatOpKind,
    is_float_left: bool,
    result_matches_left: bool,
    has_right: bool,
    right_matches_left: bool,
) -> bool {
    if !is_float_left || !result_matches_left {
        return false;
    }
    match op {
        FloatOpKind::Negate => !has_right,
        FloatOpKind::Binary => has_right && right_matches_left,
    }
}

/// Pure decision predicate `comparison_contract_holds`.
#[must_use]
pub const fn comparison_contract_holds(
    op: ScalarComparisonKind,
    operands_match: bool,
    result_is_bool: bool,
    is_equality_operand: bool,
    is_ordered_operand: bool,
) -> bool {
    if !operands_match || !result_is_bool {
        return false;
    }
    match op {
        ScalarComparisonKind::Equality => is_equality_operand,
        ScalarComparisonKind::Ordering => is_ordered_operand,
    }
}

/// Pure decision predicate `binary_contract_holds`.
#[must_use]
pub const fn binary_contract_holds(
    op: BinaryOpKind,
    operands_match: bool,
    result_matches_left: bool,
    result_is_int: bool,
    result_is_bool: bool,
    is_equality_operand: bool,
    is_int_operand: bool,
) -> bool {
    if !operands_match {
        return false;
    }
    match op {
        BinaryOpKind::Arithmetic => result_matches_left && result_is_int,
        BinaryOpKind::Equal => is_equality_operand && result_is_bool,
        BinaryOpKind::LessThan => is_int_operand && result_is_bool,
    }
}

/// Pure decision predicate `checked_arithmetic_contract_holds`.
#[must_use]
pub const fn checked_arithmetic_contract_holds(
    operands_match: bool,
    result_matches_left: bool,
    is_int_operand: bool,
    failed_is_bool: bool,
) -> bool {
    operands_match && result_matches_left && is_int_operand && failed_is_bool
}

#[cfg(test)]
#[path = "scalar_op_contract_tests.rs"]
mod tests;

#[cfg(kani)]
#[path = "scalar_op_contract_kani.rs"]
mod kani_proofs;
