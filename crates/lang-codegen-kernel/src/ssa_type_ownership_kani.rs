use crate::ssa_type_ownership::{SsaOwnership, fold_aggregate_ownership, join_ssa_ownership};

fn any_ownership() -> SsaOwnership {
    if kani::any() {
        SsaOwnership::Copyable
    } else {
        SsaOwnership::MoveOnly
    }
}

#[kani::proof]
fn verify_codegen_ownership_join_lattice_laws_exhaustive() {
    let a = any_ownership();
    let b = any_ownership();
    let c = any_ownership();
    assert!(join_ssa_ownership(a, a) == a);
    assert!(join_ssa_ownership(a, b) == join_ssa_ownership(b, a));
    assert!(
        join_ssa_ownership(join_ssa_ownership(a, b), c)
            == join_ssa_ownership(a, join_ssa_ownership(b, c))
    );
    assert!(join_ssa_ownership(a, SsaOwnership::MoveOnly) == SsaOwnership::MoveOnly);
    assert!(join_ssa_ownership(a, SsaOwnership::Copyable) == a);
}

#[kani::proof]
#[kani::unwind(6)]
fn verify_codegen_fold_aggregate_moveonly_iff_any_exhaustive() {
    let f0 = any_ownership();
    let f1 = any_ownership();
    let f2 = any_ownership();
    let res = fold_aggregate_ownership(&[f0, f1, f2]);
    let has_move = f0 == SsaOwnership::MoveOnly
        || f1 == SsaOwnership::MoveOnly
        || f2 == SsaOwnership::MoveOnly;
    assert!((res == SsaOwnership::MoveOnly) == has_move);
}

#[kani::proof]
fn verify_codegen_fold_empty_is_copyable() {
    assert!(fold_aggregate_ownership(&[]) == SsaOwnership::Copyable);
}
