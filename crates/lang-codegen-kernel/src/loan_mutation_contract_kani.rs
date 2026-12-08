use super::*;

#[kani::proof]
fn verify_loan_mutate_and_replace_disjoint() {
    let re: bool = kani::any();
    let ex: bool = kani::any();
    let vm: bool = kani::any();
    let fc: bool = kani::any();
    let tag: u8 = kani::any();
    kani::assume(tag < 3);
    let own = match tag {
        0 => LoanWriteOwnership::Copyable,
        1 => LoanWriteOwnership::MoveOnly,
        _ => LoanWriteOwnership::Other,
    };
    let m = loan_mutate_contract_holds(re, ex, vm, fc, own);
    let r = loan_replace_contract_holds(re, ex, vm, fc, own);
    assert!(!(m && r));
}

#[kani::proof]
fn verify_shared_reborrow_target_admission() {
    let eq: bool = kani::any();
    let s: bool = kani::any();
    let n: bool = kani::any();
    let ok = shared_reborrow_target_allowed(eq, s, n);
    if eq {
        assert!(ok);
    } else {
        assert_eq!(ok, s && n);
    }
}

#[kani::proof]
fn verify_consume_or_drop_rejects_range_view() {
    let re: bool = kani::any();
    let rv: bool = kani::any();
    if rv {
        assert!(!consume_or_drop_contract_holds(re, rv));
    }
}
