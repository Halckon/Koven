use crate::signal_exit_status::{
    MAX_STANDARD_SIGNAL, SIGNAL_EXIT_BASE, cancelled_signal_exit_code, is_standard_posix_signal,
};

#[test]
fn standard_signals_map_to_128_plus_signal() {
    assert_eq!(SIGNAL_EXIT_BASE, 128);
    assert_eq!(MAX_STANDARD_SIGNAL, 127);
    assert_eq!(cancelled_signal_exit_code(2), 130); // SIGINT
    assert_eq!(cancelled_signal_exit_code(15), 143); // SIGTERM
    assert_eq!(cancelled_signal_exit_code(9), 137); // SIGKILL
    assert!(is_standard_posix_signal(1));
    assert!(is_standard_posix_signal(127));
    assert!(!is_standard_posix_signal(0));
    assert!(!is_standard_posix_signal(-1));
    assert!(!is_standard_posix_signal(128));
}
