use crate::project_path_guard::{
    ProjectOutputGuard, decide_project_output_guard, project_user_pair_enabled,
};

#[test]
fn project_output_guard_and_user_pair() {
    assert_eq!(
        decide_project_output_guard(true, false, true, true),
        ProjectOutputGuard::OverlapsInput
    );
    assert_eq!(
        decide_project_output_guard(false, false, true, true),
        ProjectOutputGuard::EntersSourceDiscovery
    );
    assert_eq!(
        decide_project_output_guard(false, false, false, true),
        ProjectOutputGuard::Ok
    );
    assert!(project_user_pair_enabled(2));
    assert!(!project_user_pair_enabled(1));
    assert!(!project_user_pair_enabled(3));
}
