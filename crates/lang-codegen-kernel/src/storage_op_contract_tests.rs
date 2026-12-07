use super::*;

#[test]
fn storage_op_contracts_enforce_exchange_and_nullable_loan_rules() {
    assert!(is_exchangeable_storage_type(true, false, false));
    assert!(is_exchangeable_storage_type(false, true, false));
    assert!(!is_exchangeable_storage_type(true, false, true));
    assert!(element_swap_result_matches(true, true, true, true, false));
    assert!(element_swap_result_matches(true, false, false, false, true));
    assert!(!element_swap_result_matches(true, false, true, true, false));
    assert!(nullable_loan_presence_allowed(
        true,
        false,
        NullableLoanTargetKind::InlineNullable,
        true
    ));
    assert!(!nullable_loan_presence_allowed(
        false,
        true,
        NullableLoanTargetKind::InlineNullable,
        true
    ));
    assert!(nullable_loan_presence_allowed(
        false,
        true,
        NullableLoanTargetKind::NullableString,
        true
    ));
    assert!(field_exchange_contract_holds(
        true, false, false, true, true, true
    ));
    assert!(!field_exchange_contract_holds(
        true, false, true, true, true, true
    ));
    assert!(nullable_loan_presence_allowed(
        true,
        false,
        NullableLoanTargetKind::NullableString,
        true
    ));
}
