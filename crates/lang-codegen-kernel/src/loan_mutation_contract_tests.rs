use super::*;

#[test]
fn loan_mutation_and_shared_reborrow_contracts_are_disjoint() {
    assert!(loan_mutate_contract_holds(
        true,
        true,
        true,
        true,
        LoanWriteOwnership::Copyable
    ));
    assert!(!loan_mutate_contract_holds(
        true,
        true,
        true,
        true,
        LoanWriteOwnership::MoveOnly
    ));
    assert!(loan_replace_contract_holds(
        true,
        true,
        true,
        true,
        LoanWriteOwnership::MoveOnly
    ));
    assert!(!loan_replace_contract_holds(
        true,
        true,
        true,
        true,
        LoanWriteOwnership::Copyable
    ));
    assert!(shared_reborrow_target_allowed(true, false, false));
    assert!(shared_reborrow_target_allowed(false, true, true));
    assert!(!shared_reborrow_target_allowed(false, true, false));
    assert!(consume_or_drop_contract_holds(true, false));
    assert!(!consume_or_drop_contract_holds(true, true));
}
