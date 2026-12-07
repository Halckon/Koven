use crate::root_exchange_gate::{
    exact_provenance_valid, field_exchange_loan_conflicts, root_swap_operands_disjoint,
};

#[kani::proof]
fn verify_codegen_exact_provenance_valid_iff() {
    let nonempty: bool = kani::any();
    let equal: bool = kani::any();
    let path: bool = kani::any();
    assert_eq!(
        exact_provenance_valid(nonempty, equal, path),
        nonempty && equal && path
    );
}

#[kani::proof]
fn verify_codegen_field_exchange_loan_conflicts_exhaustive() {
    let same: bool = kani::any();
    let overlap: bool = kani::any();
    let disjoint: bool = kani::any();
    assert_eq!(
        field_exchange_loan_conflicts(same, overlap, disjoint),
        !same && overlap && !disjoint
    );
}

#[kani::proof]
fn verify_codegen_root_swap_operands_disjoint_iff() {
    let unique: usize = kani::any();
    let count: usize = kani::any();
    let overlap: bool = kani::any();
    assert_eq!(
        root_swap_operands_disjoint(unique, count, overlap),
        unique == count && !overlap
    );
}
