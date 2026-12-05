//! SSA type ownership join-semilattice kernel (`Copyable` <= `MoveOnly`).

/// Ownership lattice element for SSA types.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SsaOwnership {
    /// Value may be freely duplicated (`Copyable`).
    Copyable,
    /// Value has affine/linear move semantics (`MoveOnly`).
    MoveOnly,
}

/// Join-semilattice merge of two ownership kinds (`MoveOnly` dominates `Copyable`).
#[must_use]
pub const fn join_ssa_ownership(left: SsaOwnership, right: SsaOwnership) -> SsaOwnership {
    match (left, right) {
        (SsaOwnership::Copyable, SsaOwnership::Copyable) => SsaOwnership::Copyable,
        _ => SsaOwnership::MoveOnly,
    }
}

/// Folds a slice of field ownerships starting from `Copyable`.
#[must_use]
pub fn fold_aggregate_ownership(fields: &[SsaOwnership]) -> SsaOwnership {
    let mut acc = SsaOwnership::Copyable;
    for &field in fields {
        acc = join_ssa_ownership(acc, field);
    }
    acc
}
