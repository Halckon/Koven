use super::LoanKind;
use super::loan_conflict_kernel::{
    LoanAccessKind, access_conflicts_with_loan, effective_access_kind, field_root_can_inout,
    is_write_or_exclusive_access, loan_conflict_message,
};
use crate::type_checking::ParameterMode;

#[test]
fn loan_conflict_matrix_allows_shared_and_reserved_readers_only() {
    for access in [LoanAccessKind::Read, LoanAccessKind::SharedLoan] {
        assert!(!is_write_or_exclusive_access(access));
        assert!(!access_conflicts_with_loan(access, LoanKind::Shared, false));
        assert!(!access_conflicts_with_loan(access, LoanKind::Shared, true));
        assert!(!access_conflicts_with_loan(
            access,
            LoanKind::Exclusive,
            true
        ));
        assert!(access_conflicts_with_loan(
            access,
            LoanKind::Exclusive,
            false
        ));
    }
    for access in [
        LoanAccessKind::Move,
        LoanAccessKind::Mutation,
        LoanAccessKind::ExclusiveLoan,
    ] {
        assert!(is_write_or_exclusive_access(access));
        for kind in [LoanKind::Shared, LoanKind::Exclusive] {
            for reserved in [false, true] {
                assert!(access_conflicts_with_loan(access, kind, reserved));
            }
        }
    }
}

#[test]
fn effective_access_and_field_inout_gate_preserve_exact_semantics() {
    assert_eq!(
        effective_access_kind(LoanAccessKind::Move, false),
        LoanAccessKind::Read
    );
    assert_eq!(
        effective_access_kind(LoanAccessKind::Move, true),
        LoanAccessKind::Move
    );
    assert!(field_root_can_inout(false, None));
    assert!(!field_root_can_inout(true, Some(ParameterMode::Borrow)));
    assert!(field_root_can_inout(true, Some(ParameterMode::Inout)));
    assert_eq!(
        loan_conflict_message(LoanAccessKind::Read),
        "read conflicts with an active exclusive loan"
    );
}
