use crate::receiver_field_gate::{
    HeapFieldLoanPrecheck, ReceiverExchangeProvenance, ReceiverReadVerdict,
    check_heap_field_loan_precheck, check_receiver_exchange_provenance, check_receiver_field_read,
};

#[test]
fn receiver_field_gates_cover_all_branches() {
    assert_eq!(
        check_receiver_field_read(false, true, true),
        ReceiverReadVerdict::LoanInactive
    );
    assert_eq!(
        check_receiver_field_read(true, true, true),
        ReceiverReadVerdict::LoanDependencyActive
    );
    assert_eq!(
        check_receiver_field_read(true, false, true),
        ReceiverReadVerdict::Valid
    );
    assert_eq!(
        check_heap_field_loan_precheck(false, true, true),
        HeapFieldLoanPrecheck::LoanInactive
    );
    assert_eq!(
        check_heap_field_loan_precheck(true, true, false),
        HeapFieldLoanPrecheck::SharedPassthrough
    );
    assert_eq!(
        check_heap_field_loan_precheck(true, false, false),
        HeapFieldLoanPrecheck::InvalidInoutBase
    );
    assert_eq!(
        check_heap_field_loan_precheck(true, false, true),
        HeapFieldLoanPrecheck::CheckDependents
    );
    assert_eq!(
        check_receiver_exchange_provenance(false, true),
        ReceiverExchangeProvenance::MissingFieldProjection
    );
    assert_eq!(
        check_receiver_exchange_provenance(true, false),
        ReceiverExchangeProvenance::NotCurrentReceiver
    );
    assert_eq!(
        check_receiver_exchange_provenance(true, true),
        ReceiverExchangeProvenance::Valid
    );
}
