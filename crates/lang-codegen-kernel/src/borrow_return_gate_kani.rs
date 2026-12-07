use crate::borrow_return_gate::{
    BorrowReturnPrecheck, CallLoanArgVerdict, check_borrow_return_precheck,
    check_call_loan_argument,
};

#[kani::proof]
fn verify_codegen_borrow_return_precheck_ok_iff() {
    let roots: bool = kani::any();
    let active: bool = kani::any();
    let dep: bool = kani::any();
    assert_eq!(
        check_borrow_return_precheck(roots, active, dep) == BorrowReturnPrecheck::CheckOriginChain,
        roots && active && !dep
    );
}

#[kani::proof]
fn verify_codegen_borrow_return_priority_exhaustive() {
    let roots: bool = kani::any();
    let active: bool = kani::any();
    let dep: bool = kani::any();
    let verdict = check_borrow_return_precheck(roots, active, dep);
    if !roots {
        assert_eq!(verdict, BorrowReturnPrecheck::ReturnTypeMismatch);
    } else if !active {
        assert_eq!(verdict, BorrowReturnPrecheck::LoanInactive);
    } else if dep {
        assert_eq!(verdict, BorrowReturnPrecheck::LoanDependencyActive);
    } else {
        assert_eq!(verdict, BorrowReturnPrecheck::CheckOriginChain);
    }
}

#[kani::proof]
fn verify_codegen_call_loan_arg_valid_iff() {
    let active: bool = kani::any();
    let excl: bool = kani::any();
    let dep: bool = kani::any();
    assert_eq!(
        check_call_loan_argument(active, excl, dep) == CallLoanArgVerdict::Valid,
        active && (!excl || !dep)
    );
}
