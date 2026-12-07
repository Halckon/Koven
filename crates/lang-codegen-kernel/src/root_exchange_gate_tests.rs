use crate::root_exchange_gate::{
    exact_provenance_valid, field_exchange_loan_conflicts, root_swap_operands_disjoint,
};

#[test]
fn root_and_field_exchange_gates() {
    assert!(exact_provenance_valid(true, true, true));
    assert!(!exact_provenance_valid(false, true, true));
    assert!(!exact_provenance_valid(true, false, true));
    assert!(!exact_provenance_valid(true, true, false));
    assert!(field_exchange_loan_conflicts(false, true, false));
    assert!(!field_exchange_loan_conflicts(true, true, false));
    assert!(!field_exchange_loan_conflicts(false, true, true));
    assert!(root_swap_operands_disjoint(2, 2, false));
    assert!(!root_swap_operands_disjoint(1, 2, false));
    assert!(!root_swap_operands_disjoint(2, 2, true));
}
