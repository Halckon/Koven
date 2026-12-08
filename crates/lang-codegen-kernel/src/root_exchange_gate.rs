//! Pure root-exchange provenance, field-exchange conflict, and swap disjointness gates.

/// Returns true iff an owner/access pair satisfies exact root/place provenance preconditions.
pub const fn exact_provenance_valid(
    owner_roots_nonempty: bool,
    roots_equal: bool,
    exact_path_valid: bool,
) -> bool {
    owner_roots_nonempty && roots_equal && exact_path_valid
}

/// Returns true iff an active loan conflicts with a direct heap-field exchange.
pub const fn field_exchange_loan_conflicts(
    same_loan: bool,
    overlaps_owner: bool,
    direct_fields_disjoint: bool,
) -> bool {
    !same_loan && overlaps_owner && !direct_fields_disjoint
}

/// Returns true iff root-swap loan and owner operands are pairwise disjoint.
pub const fn root_swap_operands_disjoint(
    unique_loan_count: usize,
    loan_count: usize,
    has_overlapping_owners: bool,
) -> bool {
    unique_loan_count == loan_count && !has_overlapping_owners
}
