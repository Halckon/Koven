use crate::receiver_field_gate::{
    HeapFieldLoanPrecheck, ReceiverExchangeProvenance, ReceiverReadVerdict,
    check_heap_field_loan_precheck, check_receiver_exchange_provenance, check_receiver_field_read,
};

#[kani::proof]
fn verify_codegen_receiver_read_valid_iff() {
    let active: bool = kani::any();
    let excl: bool = kani::any();
    let dep: bool = kani::any();
    assert_eq!(
        check_receiver_field_read(active, excl, dep) == ReceiverReadVerdict::Valid,
        active && (!excl || !dep)
    );
}

#[kani::proof]
fn verify_codegen_heap_field_loan_precheck_exhaustive() {
    let active: bool = kani::any();
    let shared: bool = kani::any();
    let inout: bool = kani::any();
    let verdict = check_heap_field_loan_precheck(active, shared, inout);
    if !active {
        assert_eq!(verdict, HeapFieldLoanPrecheck::LoanInactive);
    } else if shared {
        assert_eq!(verdict, HeapFieldLoanPrecheck::SharedPassthrough);
    } else if !inout {
        assert_eq!(verdict, HeapFieldLoanPrecheck::InvalidInoutBase);
    } else {
        assert_eq!(verdict, HeapFieldLoanPrecheck::CheckDependents);
    }
}

#[kani::proof]
fn verify_codegen_receiver_exchange_provenance_valid_iff() {
    let parents: bool = kani::any();
    let current: bool = kani::any();
    assert_eq!(
        check_receiver_exchange_provenance(parents, current) == ReceiverExchangeProvenance::Valid,
        parents && current
    );
}
