use crate::element_swap_gate::{
    ElementProviderVerdict, check_element_provider, loan_borrow_conflicts,
    projected_swap_operands_valid, provider_borrow_conflicts,
};

#[test]
fn element_provider_and_conflict_rules() {
    assert_eq!(
        check_element_provider(false, true, false),
        ElementProviderVerdict::LoanInactive
    );
    assert_eq!(
        check_element_provider(true, true, false),
        ElementProviderVerdict::ExclusiveRequiresInoutParam
    );
    assert_eq!(
        check_element_provider(true, true, true),
        ElementProviderVerdict::Valid
    );
    assert_eq!(
        check_element_provider(true, false, false),
        ElementProviderVerdict::Valid
    );
    assert!(provider_borrow_conflicts(false, false, false));
    assert!(provider_borrow_conflicts(true, true, false));
    assert!(!provider_borrow_conflicts(true, true, true));
    assert!(!loan_borrow_conflicts(false, true, true, true, true));
    assert!(projected_swap_operands_valid(false, true, true, true));
    assert!(!projected_swap_operands_valid(true, false, true, true));
}
