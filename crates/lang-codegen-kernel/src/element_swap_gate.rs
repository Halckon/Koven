//! Pure provider, borrow-conflict, and projected-swap admission gates for element swaps.

/// Verdict for checking a projected element provider loan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementProviderVerdict {
    /// Provider loan satisfies projection requirements.
    Valid,
    /// Provider loan is not active.
    LoanInactive,
    /// Exclusive element projection requires an Inout parameter loan.
    ExclusiveRequiresInoutParam,
}

/// Checks an element projection provider loan.
pub const fn check_element_provider(
    loan_active: bool,
    is_exclusive: bool,
    is_parameter_loan: bool,
) -> ElementProviderVerdict {
    if !loan_active {
        ElementProviderVerdict::LoanInactive
    } else if is_exclusive && !is_parameter_loan {
        ElementProviderVerdict::ExclusiveRequiresInoutParam
    } else {
        ElementProviderVerdict::Valid
    }
}

/// Returns true iff a projected place's provider loan conflicts with the requested borrow.
pub const fn provider_borrow_conflicts(
    provider_active: bool,
    requested_exclusive: bool,
    provider_exclusive: bool,
) -> bool {
    !provider_active || (requested_exclusive && !provider_exclusive)
}

/// Returns true iff an existing active loan conflicts with a requested borrow on a place.
pub const fn loan_borrow_conflicts(
    same_origin_as_provider: bool,
    aliases_overlap: bool,
    direct_fields_disjoint: bool,
    requested_exclusive: bool,
    existing_exclusive: bool,
) -> bool {
    !same_origin_as_provider
        && aliases_overlap
        && !direct_fields_disjoint
        && (requested_exclusive || existing_exclusive)
}

/// Returns true iff the operands of `ProjectedSwap` satisfy disjoint mutable-place rules.
pub const fn projected_swap_operands_valid(
    same_loan: bool,
    aliases_overlap: bool,
    direct_fields_disjoint: bool,
    all_mutable_projections: bool,
) -> bool {
    !same_loan && (!aliases_overlap || direct_fields_disjoint) && all_mutable_projections
}
