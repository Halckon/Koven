use super::LoanKind;
use super::loan_conflict_kernel::{
    LoanAccessKind, access_conflicts_with_loan, effective_access_kind, field_root_can_inout,
    is_write_or_exclusive_access, loan_conflict_message,
};
use crate::type_checking::ParameterMode;

fn access_from_tag(tag: u8) -> LoanAccessKind {
    match tag {
        0 => LoanAccessKind::Read,
        1 => LoanAccessKind::Move,
        2 => LoanAccessKind::Mutation,
        3 => LoanAccessKind::SharedLoan,
        _ => LoanAccessKind::ExclusiveLoan,
    }
}

fn loan_kind_from_bool(is_exclusive: bool) -> LoanKind {
    if is_exclusive {
        LoanKind::Exclusive
    } else {
        LoanKind::Shared
    }
}

fn param_mode_opt_from_tag(tag: u8) -> Option<ParameterMode> {
    match tag {
        0 => None,
        1 => Some(ParameterMode::Value),
        2 => Some(ParameterMode::Borrow),
        _ => Some(ParameterMode::Inout),
    }
}

#[kani::proof]
fn verify_effective_access_and_write_partition_exhaustive() {
    let tag: u8 = kani::any();
    kani::assume(tag < 5);
    let access = access_from_tag(tag);
    let move_only: bool = kani::any();

    let eff = effective_access_kind(access, move_only);
    // Idempotent.
    assert_eq!(effective_access_kind(eff, move_only), eff);
    // Exact Copyable Move downgrade.
    if access == LoanAccessKind::Move && !move_only {
        assert_eq!(eff, LoanAccessKind::Read);
    } else {
        assert_eq!(eff, access);
    }

    // Write/exclusive partition is exact complement of Read | SharedLoan.
    let is_reader = matches!(access, LoanAccessKind::Read | LoanAccessKind::SharedLoan);
    assert_eq!(is_write_or_exclusive_access(access), !is_reader);
    assert!(!loan_conflict_message(access).is_empty());
}

#[kani::proof]
fn verify_access_conflicts_with_loan_matrix_and_monotonicity() {
    let tag: u8 = kani::any();
    kani::assume(tag < 5);
    let access = access_from_tag(tag);
    let is_exclusive: bool = kani::any();
    let loan_kind = loan_kind_from_bool(is_exclusive);
    let reserved: bool = kani::any();

    let conflicts = access_conflicts_with_loan(access, loan_kind, reserved);
    if is_write_or_exclusive_access(access) {
        assert!(conflicts);
    } else {
        assert_eq!(conflicts, is_exclusive && !reserved);
    }

    // Monotonicity: Shared -> Exclusive never removes a conflict.
    if access_conflicts_with_loan(access, LoanKind::Shared, reserved) {
        assert!(access_conflicts_with_loan(
            access,
            LoanKind::Exclusive,
            reserved
        ));
    }
    // Monotonicity: activating a reserved receiver (true -> false) never removes a conflict.
    if access_conflicts_with_loan(access, loan_kind, true) {
        assert!(access_conflicts_with_loan(access, loan_kind, false));
    }
}

#[kani::proof]
fn verify_field_root_can_inout_exhaustive() {
    let is_field: bool = kani::any();
    let m_tag: u8 = kani::any();
    kani::assume(m_tag < 4);
    let mode = param_mode_opt_from_tag(m_tag);

    let allowed = field_root_can_inout(is_field, mode);
    if !is_field {
        assert!(allowed);
    } else {
        assert_eq!(allowed, mode == Some(ParameterMode::Inout));
    }
}
