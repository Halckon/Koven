use crate::build_cleanup_exit_status::{
    BUILD_DIAGNOSTICS_EXIT_CODE, BUILD_OPERATIONAL_EXIT_CODE, status_after_build_cleanup,
};

#[kani::proof]
fn verify_cli_build_cleanup_failed_always_two_full_u8() {
    let base: u8 = kani::any();
    assert!(status_after_build_cleanup(base, true) == BUILD_OPERATIONAL_EXIT_CODE);
}

#[kani::proof]
fn verify_cli_build_cleanup_ok_preserves_base_full_u8() {
    let base: u8 = kani::any();
    assert!(status_after_build_cleanup(base, false) == base);
}

#[kani::proof]
fn verify_cli_build_cleanup_constants() {
    assert!(BUILD_DIAGNOSTICS_EXIT_CODE == 1);
    assert!(BUILD_OPERATIONAL_EXIT_CODE == 2);
    assert!(BUILD_DIAGNOSTICS_EXIT_CODE != BUILD_OPERATIONAL_EXIT_CODE);
}
