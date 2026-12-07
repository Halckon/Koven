use super::*;

#[test]
fn exclusive_loan_conflict_and_nullable_branch_gates_match_spec() {
    assert!(place_exclusive_loan_conflicts(true, true, false, false));
    assert!(!place_exclusive_loan_conflicts(false, true, false, false));
    assert!(!place_exclusive_loan_conflicts(true, true, true, false));
    assert!(!place_exclusive_loan_conflicts(true, true, false, true));
    assert_eq!(
        check_nullable_loan_branch(false, true),
        NullableLoanBranchStatus::LoanInactive
    );
    assert_eq!(
        check_nullable_loan_branch(true, true),
        NullableLoanBranchStatus::SuspendedRootUse
    );
    assert_eq!(
        check_nullable_loan_branch(true, false),
        NullableLoanBranchStatus::Ok
    );
    assert!(!terminator_checks_pending_writebacks(true, false));
    assert!(!terminator_checks_pending_writebacks(false, true));
    assert!(terminator_checks_pending_writebacks(false, false));
}
