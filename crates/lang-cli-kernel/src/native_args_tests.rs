use crate::native_args::{child_exit_status_from_raw, status_after_run_cleanup};

#[test]
fn child_exit_status_handles_code_signal_and_fallback() {
    assert_eq!(child_exit_status_from_raw(Some(0), None), 0);
    assert_eq!(child_exit_status_from_raw(Some(42), Some(9)), 42);
    assert_eq!(child_exit_status_from_raw(Some(300), None), 1);
    assert_eq!(child_exit_status_from_raw(Some(-1), None), 1);
    assert_eq!(child_exit_status_from_raw(None, Some(6)), 134);
    assert_eq!(child_exit_status_from_raw(None, Some(15)), 143);
    assert_eq!(child_exit_status_from_raw(None, Some(200)), u8::MAX);
    assert_eq!(child_exit_status_from_raw(None, None), 1);
}

#[test]
fn run_cleanup_preserves_nonzero_and_upgrades_zero_to_two() {
    assert_eq!(status_after_run_cleanup(0, true), 0);
    assert_eq!(status_after_run_cleanup(0, false), 2);
    assert_eq!(status_after_run_cleanup(7, false), 7);
    assert_eq!(status_after_run_cleanup(1, true), 1);
}
