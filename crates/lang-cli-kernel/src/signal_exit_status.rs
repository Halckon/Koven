//! POSIX signal cancellation exit code mapping (`128 + signal`) for `lang-cli`.

/// Base offset added to a POSIX signal number to form a shell-compatible exit code.
pub const SIGNAL_EXIT_BASE: i32 = 128;

/// Maximum standard POSIX signal number fitting in `128 + signal <= 255`.
pub const MAX_STANDARD_SIGNAL: i32 = 127;

/// Computes the shell-compatible exit code (`(128 + signal) as u8`) when a
/// command is cancelled by a POSIX signal.
#[must_use]
pub const fn cancelled_signal_exit_code(signal: i32) -> u8 {
    signal.wrapping_add(SIGNAL_EXIT_BASE) as u8
}

/// Returns `true` iff `signal` lies in the standard positive POSIX range `1..=127`.
#[must_use]
pub const fn is_standard_posix_signal(signal: i32) -> bool {
    signal >= 1 && signal <= MAX_STANDARD_SIGNAL
}
