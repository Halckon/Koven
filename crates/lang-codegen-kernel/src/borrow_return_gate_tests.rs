use crate::borrow_return_gate::{
    BorrowReturnPrecheck, CallLoanArgVerdict, check_borrow_return_precheck,
    check_call_loan_argument,
};

#[test]
fn borrow_return_and_call_loan_arg_gates() {
    assert_eq!(
        check_borrow_return_precheck(false, false, true),
        BorrowReturnPrecheck::ReturnTypeMismatch
    );
    assert_eq!(
        check_borrow_return_precheck(true, false, true),
        BorrowReturnPrecheck::LoanInactive
    );
    assert_eq!(
        check_borrow_return_precheck(true, true, true),
        BorrowReturnPrecheck::LoanDependencyActive
    );
    assert_eq!(
        check_borrow_return_precheck(true, true, false),
        BorrowReturnPrecheck::CheckOriginChain
    );
    assert_eq!(
        check_call_loan_argument(false, true, true),
        CallLoanArgVerdict::LoanInactive
    );
    assert_eq!(
        check_call_loan_argument(true, true, true),
        CallLoanArgVerdict::LoanDependencyActive
    );
    assert_eq!(
        check_call_loan_argument(true, false, true),
        CallLoanArgVerdict::Valid
    );
}
