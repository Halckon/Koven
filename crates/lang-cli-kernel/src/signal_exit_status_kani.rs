use crate::signal_exit_status::{
    MAX_STANDARD_SIGNAL, SIGNAL_EXIT_BASE, cancelled_signal_exit_code, is_standard_posix_signal,
};

#[kani::proof]
fn verify_cli_signal_exit_code_standard_range_full_i32() {
    let sig: i32 = kani::any();
    if is_standard_posix_signal(sig) {
        let code = cancelled_signal_exit_code(sig);
        assert!(code >= 129);
        assert!(code != 0);
        assert!((code as i32) == SIGNAL_EXIT_BASE + sig);
    }
}

#[kani::proof]
fn verify_cli_signal_exit_code_injective_standard_full_i32() {
    let a: i32 = kani::any();
    let b: i32 = kani::any();
    if is_standard_posix_signal(a) && is_standard_posix_signal(b) {
        assert!((cancelled_signal_exit_code(a) == cancelled_signal_exit_code(b)) == (a == b));
    }
}

#[kani::proof]
fn verify_cli_signal_exit_constants() {
    assert!(SIGNAL_EXIT_BASE == 128);
    assert!(MAX_STANDARD_SIGNAL == 127);
    assert!(!is_standard_posix_signal(0));
    assert!(!is_standard_posix_signal(128));
    assert!(is_standard_posix_signal(1));
    assert!(is_standard_posix_signal(127));
}
