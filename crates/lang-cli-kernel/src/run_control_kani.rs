//! Kani 有界模型检验 harness：验证 `run_control` 的信号位编码不覆盖首个信号、SIGKILL 升级与回收门禁。

use crate::run_control::{
    REPEATED_SIGNAL_FLAG, can_reap_child, extract_cancelled_signal, is_repeated_signal,
    record_signal_state, should_escalate_sigkill,
};

#[kani::proof]
fn verify_cli_run_control_signal_state_preserves_first() {
    let first_sig: usize = kani::any();
    let second_sig: usize = kani::any();
    kani::assume(first_sig > 0 && first_sig < REPEATED_SIGNAL_FLAG);
    kani::assume(second_sig > 0 && second_sig < REPEATED_SIGNAL_FLAG);

    assert_eq!(extract_cancelled_signal(0), None);
    assert!(!is_repeated_signal(0));

    let s1 = record_signal_state(0, first_sig);
    assert_eq!(extract_cancelled_signal(s1), Some(first_sig));
    assert!(!is_repeated_signal(s1));

    let s2 = record_signal_state(s1, second_sig);
    // Repeated signal never overwrites the first recorded signal and sets REPEATED flag.
    assert_eq!(extract_cancelled_signal(s2), Some(first_sig));
    assert!(is_repeated_signal(s2));
}

#[kani::proof]
fn verify_cli_run_control_escalate_sigkill_exhaustive() {
    let killed: bool = kani::any();
    let repeated: bool = kani::any();
    let grace: bool = kani::any();

    let escalate = should_escalate_sigkill(killed, repeated, grace);
    if killed {
        assert!(!escalate);
    } else {
        assert_eq!(escalate, repeated || grace);
    }
}

#[kani::proof]
fn verify_cli_run_control_reap_gate_exhaustive() {
    let out: bool = kani::any();
    let err: bool = kani::any();
    let forwarded: bool = kani::any();
    let killed: bool = kani::any();

    let reap = can_reap_child(out, err, forwarded, killed);
    // Never reap if either pipe is still open, or if cancellation was forwarded without SIGKILL.
    if !out || !err {
        assert!(!reap);
    }
    if forwarded && !killed {
        assert!(!reap);
    }
    if out && err && (!forwarded || killed) {
        assert!(reap);
    }
}
