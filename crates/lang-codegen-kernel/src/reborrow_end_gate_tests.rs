use crate::reborrow_end_gate::{LoanEndVerdict, check_loan_end, same_unique_origin};

#[test]
fn loan_end_priority_order() {
    assert_eq!(
        check_loan_end(true, true, false),
        LoanEndVerdict::OwnerLoanConflict
    );
    assert_eq!(
        check_loan_end(false, true, false),
        LoanEndVerdict::LoanDependencyActive
    );
    assert_eq!(
        check_loan_end(false, false, false),
        LoanEndVerdict::LoanInactive
    );
    assert_eq!(check_loan_end(false, false, true), LoanEndVerdict::Ended);
}

#[test]
fn same_unique_origin_behavior() {
    assert!(same_unique_origin(3, 3, None, None));
    assert!(same_unique_origin(1, 2, Some(9), Some(9)));
    assert!(!same_unique_origin(1, 2, Some(9), Some(8)));
    assert!(!same_unique_origin(1, 2, None, Some(9)));
}
