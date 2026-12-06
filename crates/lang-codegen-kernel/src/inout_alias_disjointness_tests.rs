use crate::inout_alias_disjointness::{
    can_activate_inout_writeback, is_exclusive_loan_disjoint, is_value_blocked_by_writeback,
    requires_local_root_writeback,
};

#[test]
fn inout_disjointness_and_writeback_rules() {
    assert!(!is_exclusive_loan_disjoint(true, false, true));
    assert!(is_exclusive_loan_disjoint(false, false, false));
    assert!(!is_exclusive_loan_disjoint(false, true, false));
    assert!(is_exclusive_loan_disjoint(false, true, true));

    assert!(requires_local_root_writeback(true, false, false));
    assert!(!requires_local_root_writeback(false, false, false));
    assert!(!requires_local_root_writeback(true, true, false));
    assert!(!requires_local_root_writeback(true, false, true));

    assert!(can_activate_inout_writeback(true, true, false));
    assert!(!can_activate_inout_writeback(false, true, false));
    assert!(!can_activate_inout_writeback(true, false, false));
    assert!(!can_activate_inout_writeback(true, true, true));

    assert!(is_value_blocked_by_writeback(true, false));
    assert!(!is_value_blocked_by_writeback(true, true));
    assert!(!is_value_blocked_by_writeback(false, false));
}
