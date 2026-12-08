use super::*;

#[test]
fn rhs_join_gates_enforce_diamond_and_terminal_contract() {
    assert!(is_rhs_join_signature(3, 4, true, true, true));
    assert!(!is_rhs_join_signature(2, 4, true, true, true));
    assert!(!is_rhs_join_signature(3, 5, true, true, true));
    assert!(is_rhs_diamond_topology(true, true, 1, 1, 1));
    assert!(!is_rhs_diamond_topology(false, true, 1, 1, 1));
    assert!(!is_rhs_diamond_topology(true, true, 2, 1, 1));
    assert!(is_rhs_done_terminal_valid(
        true, true, true, true, true, true, true
    ));
    assert!(!is_rhs_done_terminal_valid(
        true, true, true, true, true, false, true
    ));
}
