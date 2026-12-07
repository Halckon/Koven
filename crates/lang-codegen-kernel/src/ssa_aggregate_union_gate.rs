//! Pure ownership derivation and header validation for SSA aggregates and tagged unions.

/// Kernel-level ownership category mirroring `ssa::model::Ownership`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompositeOwnership {
    /// Bitwise copyable value.
    Copyable,
    /// Affine/move-only value.
    MoveOnly,
}

/// Derives composite ownership from whether any constituent field or variant is `MoveOnly`.
pub const fn derive_composite_ownership(any_member_move_only: bool) -> CompositeOwnership {
    if any_member_move_only {
        CompositeOwnership::MoveOnly
    } else {
        CompositeOwnership::Copyable
    }
}

/// Returns `true` iff a declared aggregate ownership matches the derived field ownership.
pub const fn is_valid_aggregate_ownership(
    declared: CompositeOwnership,
    any_field_move_only: bool,
) -> bool {
    matches!(
        (declared, derive_composite_ownership(any_field_move_only)),
        (CompositeOwnership::Copyable, CompositeOwnership::Copyable)
            | (CompositeOwnership::MoveOnly, CompositeOwnership::MoveOnly)
    )
}

/// Returns `true` iff a tagged union has at least one variant and matches derived ownership.
pub const fn is_valid_tagged_union_header(
    variant_count: usize,
    declared: CompositeOwnership,
    any_variant_move_only: bool,
) -> bool {
    variant_count > 0 && is_valid_aggregate_ownership(declared, any_variant_move_only)
}
