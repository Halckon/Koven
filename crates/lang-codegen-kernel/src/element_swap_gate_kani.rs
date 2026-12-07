use crate::element_swap_gate::{
    ElementProviderVerdict, check_element_provider, loan_borrow_conflicts,
    projected_swap_operands_valid, provider_borrow_conflicts,
};

#[kani::proof]
fn verify_codegen_element_provider_valid_iff() {
    let active: bool = kani::any();
    let exclusive: bool = kani::any();
    let param: bool = kani::any();
    assert_eq!(
        check_element_provider(active, exclusive, param) == ElementProviderVerdict::Valid,
        active && (!exclusive || param)
    );
}

#[kani::proof]
fn verify_codegen_provider_and_loan_conflict_rules() {
    let p_active: bool = kani::any();
    let req_excl: bool = kani::any();
    let p_excl: bool = kani::any();
    assert_eq!(
        provider_borrow_conflicts(p_active, req_excl, p_excl),
        !p_active || (req_excl && !p_excl)
    );
    let same_orig: bool = kani::any();
    let overlap: bool = kani::any();
    let disjoint: bool = kani::any();
    let ex_excl: bool = kani::any();
    if same_orig || !overlap || disjoint || (!req_excl && !ex_excl) {
        assert!(!loan_borrow_conflicts(
            same_orig, overlap, disjoint, req_excl, ex_excl
        ));
    } else {
        assert!(loan_borrow_conflicts(
            same_orig, overlap, disjoint, req_excl, ex_excl
        ));
    }
}

#[kani::proof]
fn verify_codegen_projected_swap_operands_valid_iff() {
    let same: bool = kani::any();
    let overlap: bool = kani::any();
    let disjoint: bool = kani::any();
    let mutable: bool = kani::any();
    assert_eq!(
        projected_swap_operands_valid(same, overlap, disjoint, mutable),
        !same && (!overlap || disjoint) && mutable
    );
}
