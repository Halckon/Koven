use crate::string_ownership_operand::{
    StringViewVerdict, check_string_loan_operand, check_string_value_operand,
};

#[kani::proof]
fn verify_codegen_string_value_operand_exhaustive() {
    let available: bool = kani::any();
    let exclusive: bool = kani::any();
    let verdict = check_string_value_operand(available, exclusive);
    if !available {
        assert_eq!(verdict, StringViewVerdict::ValueUnavailable);
    } else if exclusive {
        assert_eq!(verdict, StringViewVerdict::OwnerLoanConflict);
    } else {
        assert_eq!(verdict, StringViewVerdict::Valid);
    }
}

#[kani::proof]
fn verify_codegen_string_loan_operand_iff() {
    let active: bool = kani::any();
    let verdict = check_string_loan_operand(active);
    assert_eq!(
        verdict,
        if active {
            StringViewVerdict::Valid
        } else {
            StringViewVerdict::LoanInactive
        }
    );
}

#[kani::proof]
fn verify_codegen_string_value_valid_iff_available_and_no_exclusive() {
    let available: bool = kani::any();
    let exclusive: bool = kani::any();
    assert_eq!(
        check_string_value_operand(available, exclusive) == StringViewVerdict::Valid,
        available && !exclusive
    );
}
