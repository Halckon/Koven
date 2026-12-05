use crate::build_cleanup_exit_status::{
    BUILD_DIAGNOSTICS_EXIT_CODE, BUILD_OPERATIONAL_EXIT_CODE, status_after_build_cleanup,
};

#[test]
fn build_cleanup_status_rules() {
    assert_eq!(BUILD_DIAGNOSTICS_EXIT_CODE, 1);
    assert_eq!(BUILD_OPERATIONAL_EXIT_CODE, 2);
    assert_eq!(status_after_build_cleanup(1, false), 1);
    assert_eq!(status_after_build_cleanup(1, true), 2);
    assert_eq!(status_after_build_cleanup(2, false), 2);
    assert_eq!(status_after_build_cleanup(2, true), 2);
}
