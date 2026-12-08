//! Pure string literal, scalar-to-string, and string binary view contracts.
//!
//! Extracted from `crates/lang-codegen/src/ssa/verify_operation/text.rs` (SPEC-0666).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Classification enum `StringOperandRole` for `text_op_contract`.
pub enum StringOperandRole {
    /// Variant `Value`.
    Value,
    /// Variant `SharedLoan`.
    SharedLoan,
    /// Variant `ExclusiveLoan`.
    ExclusiveLoan,
    /// Variant `Place`.
    Place,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Classification enum `StringScalarSourceKind` for `text_op_contract`.
pub enum StringScalarSourceKind {
    /// Variant `Boolean`.
    Boolean,
    /// Variant `Char`.
    Char,
    /// Variant `IntWidth8`.
    IntWidth8,
    /// Variant `IntWidth16`.
    IntWidth16,
    /// Variant `IntWidth32`.
    IntWidth32,
    /// Variant `IntWidth64`.
    IntWidth64,
    /// Float with binary32 representation.
    Float32,
    /// Float with binary64 representation.
    Float64,
    /// Variant `Other`.
    Other,
}

/// Pure decision predicate `string_literal_contract_holds`.
#[must_use]
pub const fn string_literal_contract_holds(
    is_string_owner: bool,
    byte_len: u64,
    max_byte_len: u64,
    valid_utf8: bool,
    result_matches_string: bool,
) -> bool {
    is_string_owner && byte_len <= max_byte_len && valid_utf8 && result_matches_string
}

/// Pure decision predicate `string_from_scalar_allowed`.
#[must_use]
pub const fn string_from_scalar_allowed(
    kind: StringScalarSourceKind,
    result_is_string_owner: bool,
) -> bool {
    result_is_string_owner && !matches!(kind, StringScalarSourceKind::Other)
}

/// Pure decision predicate `string_view_operand_allowed`.
#[must_use]
pub const fn string_view_operand_allowed(
    role: StringOperandRole,
    allow_nullable: bool,
    is_nullable_string: bool,
    is_string_owner: bool,
) -> bool {
    if matches!(role, StringOperandRole::Place) {
        return false;
    }
    if allow_nullable && is_nullable_string {
        return true;
    }
    !matches!(role, StringOperandRole::ExclusiveLoan) && is_string_owner
}

/// Pure decision predicate `string_binary_result_allowed`.
#[must_use]
pub const fn string_binary_result_allowed(
    operands_valid_and_matching: bool,
    returns_boolean: bool,
    result_is_bool: bool,
    result_matches_left: bool,
) -> bool {
    if !operands_valid_and_matching {
        return false;
    }
    if returns_boolean {
        result_is_bool
    } else {
        result_matches_left
    }
}

#[cfg(test)]
#[path = "text_op_contract_tests.rs"]
mod tests;

#[cfg(kani)]
#[path = "text_op_contract_kani.rs"]
mod kani_proofs;
