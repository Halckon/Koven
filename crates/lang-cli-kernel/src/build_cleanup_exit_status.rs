//! Exit status protocol for `kovenc build` error rendering and staging cleanup failure.

/// Exit code for frontend diagnostics emitted by `kovenc build`.
pub const BUILD_DIAGNOSTICS_EXIT_CODE: u8 = 1;

/// Exit code for usage or operational/cleanup failures emitted by `kovenc build`.
pub const BUILD_OPERATIONAL_EXIT_CODE: u8 = 2;

/// Computes the exit status for `kovenc build` error rendering:
/// `BUILD_OPERATIONAL_EXIT_CODE` (2) if staging cleanup failed, otherwise `base_status`.
#[must_use]
pub const fn status_after_build_cleanup(base_status: u8, cleanup_failed: bool) -> u8 {
    if cleanup_failed {
        BUILD_OPERATIONAL_EXIT_CODE
    } else {
        base_status
    }
}
