use crate::string_ownership_operand::{
    StringViewVerdict, check_string_loan_operand, check_string_value_operand,
};

#[test]
fn string_operand_verdicts() {
    assert_eq!(
        check_string_value_operand(true, false),
        StringViewVerdict::Valid
    );
    assert_eq!(
        check_string_value_operand(false, true),
        StringViewVerdict::ValueUnavailable
    );
    assert_eq!(
        check_string_value_operand(true, true),
        StringViewVerdict::OwnerLoanConflict
    );
    assert_eq!(check_string_loan_operand(true), StringViewVerdict::Valid);
    assert_eq!(
        check_string_loan_operand(false),
        StringViewVerdict::LoanInactive
    );
}
