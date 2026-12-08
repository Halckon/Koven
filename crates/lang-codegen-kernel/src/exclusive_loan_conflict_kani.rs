use super::*;

#[kani::proof]
fn verify_place_exclusive_loan_conflict_exclusions() {
    let ex: bool = kani::any();
    let ov: bool = kani::any();
    let dj: bool = kani::any();
    let anc: bool = kani::any();
    let c = place_exclusive_loan_conflicts(ex, ov, dj, anc);
    if !ex || dj || anc {
        assert!(!c);
    }
}

#[kani::proof]
fn verify_nullable_loan_branch_precedence() {
    let active: bool = kani::any();
    let susp: bool = kani::any();
    let st = check_nullable_loan_branch(active, susp);
    if !active {
        assert_eq!(st, NullableLoanBranchStatus::LoanInactive);
    } else {
        assert_eq!(st == NullableLoanBranchStatus::Ok, !susp);
    }
}

#[kani::proof]
fn verify_terminator_writeback_guard() {
    let ab: bool = kani::any();
    let un: bool = kani::any();
    assert_eq!(terminator_checks_pending_writebacks(ab, un), !ab && !un);
}
