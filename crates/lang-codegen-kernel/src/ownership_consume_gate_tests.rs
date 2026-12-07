use super::*;

#[test]
fn ownership_consume_and_live_in_gates_preserve_precedence() {
    assert_eq!(
        check_consume_value(false, false, true),
        ConsumeValueStatus::AllowedCopyable
    );
    assert_eq!(
        check_consume_value(true, false, true),
        ConsumeValueStatus::ValueUnavailable
    );
    assert_eq!(
        check_consume_value(true, true, true),
        ConsumeValueStatus::OwnerLoanConflict
    );
    assert_eq!(
        check_consume_value(true, true, false),
        ConsumeValueStatus::ConsumedMoveOnly
    );
    assert!(is_hidden_linear_live_in(true, false, false));
    assert!(!is_hidden_linear_live_in(true, true, false));
    assert!(!is_hidden_linear_live_in(true, false, true));
    assert!(should_retain_loan_at_exit(true, true));
    assert!(!should_retain_loan_at_exit(false, true));
    assert!(should_retain_loan_at_exit(false, false));
}
