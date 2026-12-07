use crate::reborrow_end_gate::{LoanEndVerdict, check_loan_end, same_unique_origin};

#[kani::proof]
fn verify_codegen_loan_end_ended_iff() {
    let holder: bool = kani::any();
    let descendant: bool = kani::any();
    let active: bool = kani::any();
    assert_eq!(
        check_loan_end(holder, descendant, active) == LoanEndVerdict::Ended,
        !holder && !descendant && active
    );
}

#[kani::proof]
fn verify_codegen_loan_end_priority_exhaustive() {
    let holder: bool = kani::any();
    let descendant: bool = kani::any();
    let active: bool = kani::any();
    let verdict = check_loan_end(holder, descendant, active);
    if holder {
        assert_eq!(verdict, LoanEndVerdict::OwnerLoanConflict);
    } else if descendant {
        assert_eq!(verdict, LoanEndVerdict::LoanDependencyActive);
    } else if !active {
        assert_eq!(verdict, LoanEndVerdict::LoanInactive);
    } else {
        assert_eq!(verdict, LoanEndVerdict::Ended);
    }
}

#[kani::proof]
fn verify_codegen_same_unique_origin_refl_and_symm() {
    let left: usize = kani::any();
    let right: usize = kani::any();
    let left_u: Option<usize> = kani::any();
    let right_u: Option<usize> = kani::any();
    assert!(same_unique_origin(left, left, left_u, left_u));
    assert_eq!(
        same_unique_origin(left, right, left_u, right_u),
        same_unique_origin(right, left, right_u, left_u)
    );
}
