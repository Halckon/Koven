use crate::native_args::{child_exit_status_from_raw, status_after_run_cleanup};

#[kani::proof]
fn verify_cli_native_child_exit_status_full_i32() {
    let has_code: bool = kani::any();
    let code_val: i32 = kani::any();
    let has_signal: bool = kani::any();
    let signal_val: i32 = kani::any();

    let code = if has_code { Some(code_val) } else { None };
    let signal = if has_signal { Some(signal_val) } else { None };
    let status = child_exit_status_from_raw(code, signal);

    if has_code {
        if (0..=255).contains(&code_val) {
            assert_eq!(status, code_val as u8);
        } else {
            assert_eq!(status, 1);
        }
    } else if has_signal {
        if (0..=127).contains(&signal_val) {
            assert_eq!(status, (128 + signal_val) as u8);
        } else if (-128..0).contains(&signal_val) {
            assert_eq!(status, (128 + signal_val) as u8);
        } else {
            assert_eq!(status, u8::MAX);
        }
    } else {
        assert_eq!(status, 1);
    }
}

#[kani::proof]
fn verify_cli_native_run_cleanup_status_full_u8() {
    let current: u8 = kani::any();
    let cleanup_ok: bool = kani::any();
    let next = status_after_run_cleanup(current, cleanup_ok);

    if cleanup_ok {
        assert_eq!(next, current);
    } else if current == 0 {
        assert_eq!(next, 2);
    } else {
        assert_eq!(next, current);
    }
}

#[kani::proof]
fn verify_cli_native_run_cleanup_never_masks_failure() {
    let current: u8 = kani::any();
    let cleanup_ok: bool = kani::any();
    let next = status_after_run_cleanup(current, cleanup_ok);

    if current != 0 {
        assert_ne!(next, 0);
        assert_eq!(next, current);
    }
    if !cleanup_ok {
        assert_ne!(next, 0);
    }
}
