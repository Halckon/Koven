use crate::ssa_type_ownership::{SsaOwnership, fold_aggregate_ownership, join_ssa_ownership};

#[test]
fn ownership_semilattice_laws() {
    assert_eq!(
        join_ssa_ownership(SsaOwnership::Copyable, SsaOwnership::Copyable),
        SsaOwnership::Copyable
    );
    assert_eq!(
        join_ssa_ownership(SsaOwnership::Copyable, SsaOwnership::MoveOnly),
        SsaOwnership::MoveOnly
    );
    assert_eq!(
        join_ssa_ownership(SsaOwnership::MoveOnly, SsaOwnership::Copyable),
        SsaOwnership::MoveOnly
    );
    assert_eq!(
        join_ssa_ownership(SsaOwnership::MoveOnly, SsaOwnership::MoveOnly),
        SsaOwnership::MoveOnly
    );
    assert_eq!(fold_aggregate_ownership(&[]), SsaOwnership::Copyable);
    assert_eq!(
        fold_aggregate_ownership(&[SsaOwnership::Copyable, SsaOwnership::MoveOnly]),
        SsaOwnership::MoveOnly
    );
}
