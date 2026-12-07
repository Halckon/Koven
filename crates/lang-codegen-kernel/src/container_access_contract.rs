//! Pure sequential container length, element-place projection, and element-replace contracts.
//!
//! Extracted from `crates/lang-codegen/src/ssa/verify_operation.rs` (SPEC-0677).

/// Entity role of a container operand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerOwnerRole {
    /// Owned value.
    Value,
    /// Shared borrow loan.
    SharedLoan,
    /// Exclusive borrow loan.
    ExclusiveLoan,
    /// Raw storage place (rejected).
    Place,
}

/// Sequential container kind classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeqContainerKind {
    /// Immutable `List`.
    List,
    /// Mutable `MutableList`.
    MutableList,
    /// Fixed-size array / other mutable-element sequential container.
    FixedArray,
}

/// Pure contract for `Operation::ContainerLength`.
#[must_use]
pub const fn container_length_allowed(
    role: ContainerOwnerRole,
    is_seq_container: bool,
    result_is_int: bool,
) -> bool {
    matches!(
        role,
        ContainerOwnerRole::Value | ContainerOwnerRole::SharedLoan
    ) && is_seq_container
        && result_is_int
}

/// Pure contract for `Operation::ContainerElementPlace`.
#[must_use]
pub const fn container_element_place_allowed(
    role: ContainerOwnerRole,
    kind: SeqContainerKind,
    index_is_int: bool,
    result_matches_element_place: bool,
) -> bool {
    if matches!(role, ContainerOwnerRole::Place) {
        return false;
    }
    if matches!(role, ContainerOwnerRole::ExclusiveLoan) && matches!(kind, SeqContainerKind::List) {
        return false;
    }
    index_is_int && result_matches_element_place
}

/// Pure contract for `Operation::ContainerReplace`.
#[must_use]
pub const fn container_replace_allowed(
    elements_are_mutable: bool,
    results_empty: bool,
    index_is_int: bool,
    value_matches_element: bool,
) -> bool {
    results_empty && elements_are_mutable && index_is_int && value_matches_element
}

#[cfg(test)]
#[path = "container_access_contract_tests.rs"]
mod tests;

#[cfg(kani)]
#[path = "container_access_contract_kani.rs"]
mod kani_proofs;
