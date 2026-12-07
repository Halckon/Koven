//! Pure storage exchange, element-swap, and nullable-loan presence contracts.
//!
//! Extracted from `crates/lang-codegen/src/ssa/verify_operation/storage.rs` (SPEC-0665).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Classification enum `NullableLoanTargetKind` for `storage_op_contract`.
pub enum NullableLoanTargetKind {
    /// Variant `NullableHandleToSharedOwner`.
    NullableHandleToSharedOwner,
    /// Variant `NullableHandleOther`.
    NullableHandleOther,
    /// Variant `InlineNullable`.
    InlineNullable,
    /// Variant `MapResult`.
    MapResult,
    /// Variant `NullableString`.
    NullableString,
    /// Variant `Other`.
    Other,
}

/// Pure decision predicate `is_exchangeable_storage_type`.
#[must_use]
pub const fn is_exchangeable_storage_type(
    is_first_class: bool,
    is_unit: bool,
    is_concrete_closure: bool,
) -> bool {
    (is_first_class || is_unit) && !is_concrete_closure
}

/// Pure decision predicate `element_swap_result_matches`.
#[must_use]
pub const fn element_swap_result_matches(
    loans_exclusive_and_matching: bool,
    has_root: bool,
    root_matches_target: bool,
    result_matches_single_target: bool,
    results_empty: bool,
) -> bool {
    if !loans_exclusive_and_matching {
        return false;
    }
    if has_root {
        root_matches_target && result_matches_single_target
    } else {
        results_empty
    }
}

/// Pure decision predicate `nullable_loan_presence_allowed`.
#[must_use]
pub const fn nullable_loan_presence_allowed(
    is_shared_loan: bool,
    is_exclusive_loan: bool,
    target: NullableLoanTargetKind,
    result_is_bool: bool,
) -> bool {
    if !result_is_bool {
        return false;
    }
    if is_shared_loan {
        matches!(
            target,
            NullableLoanTargetKind::NullableHandleToSharedOwner
                | NullableLoanTargetKind::NullableHandleOther
                | NullableLoanTargetKind::InlineNullable
                | NullableLoanTargetKind::MapResult
                | NullableLoanTargetKind::NullableString
        )
    } else if is_exclusive_loan {
        matches!(
            target,
            NullableLoanTargetKind::NullableHandleToSharedOwner
                | NullableLoanTargetKind::NullableString
        )
    } else {
        false
    }
}

/// Pure decision predicate `field_exchange_contract_holds`.
#[must_use]
pub const fn field_exchange_contract_holds(
    is_first_class: bool,
    is_unit: bool,
    is_concrete_closure: bool,
    replacement_matches: bool,
    loan_exclusive_matching: bool,
    result_matches_single: bool,
) -> bool {
    is_exchangeable_storage_type(is_first_class, is_unit, is_concrete_closure)
        && replacement_matches
        && loan_exclusive_matching
        && result_matches_single
}

#[cfg(test)]
#[path = "storage_op_contract_tests.rs"]
mod tests;

#[cfg(kani)]
#[path = "storage_op_contract_kani.rs"]
mod kani_proofs;
