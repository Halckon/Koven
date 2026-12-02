use crate::run_control::{
    REPEATED_SIGNAL_FLAG, can_reap_child, extract_cancelled_signal, is_repeated_signal,
    record_signal_state, should_escalate_sigkill,
};

#[test]
fn signal_state_preserves_first_and_marks_repeated() {
    assert_eq!(extract_cancelled_signal(0), None);
    let s1 = record_signal_state(0, 15);
    assert_eq!(s1, 15);
    assert_eq!(extract_cancelled_signal(s1), Some(15));
    assert!(!is_repeated_signal(s1));

    let s2 = record_signal_state(s1, 2);
    assert_eq!(s2, 15 | REPEATED_SIGNAL_FLAG);
    assert_eq!(extract_cancelled_signal(s2), Some(15));
    assert!(is_repeated_signal(s2));
}

#[test]
fn escalation_and_reap_gates_enforce_pgid_safety() {
    assert!(!should_escalate_sigkill(true, true, true));
    assert!(should_escalate_sigkill(false, true, false));
    assert!(should_escalate_sigkill(false, false, true));
    assert!(!should_escalate_sigkill(false, false, false));

    assert!(can_reap_child(true, true, false, false));
    assert!(!can_reap_child(true, true, true, false));
    assert!(can_reap_child(true, true, true, true));
    assert!(!can_reap_child(true, false, false, false));
}
