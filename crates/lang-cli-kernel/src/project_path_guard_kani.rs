use crate::project_path_guard::{
    ProjectOutputGuard, decide_project_output_guard, project_user_pair_enabled,
};

#[kani::proof]
fn verify_cli_project_output_guard_exhaustive() {
    let om: bool = kani::any();
    let os: bool = kani::any();
    let ko: bool = kani::any();
    let ir: bool = kani::any();
    let guard = decide_project_output_guard(om, os, ko, ir);

    if om || os {
        assert_eq!(guard, ProjectOutputGuard::OverlapsInput);
    } else if ko && ir {
        assert_eq!(guard, ProjectOutputGuard::EntersSourceDiscovery);
    } else {
        assert_eq!(guard, ProjectOutputGuard::Ok);
    }
}

#[kani::proof]
fn verify_cli_project_output_guard_ok_iff_exhaustive() {
    let om: bool = kani::any();
    let os: bool = kani::any();
    let ko: bool = kani::any();
    let ir: bool = kani::any();
    let guard = decide_project_output_guard(om, os, ko, ir);
    assert_eq!(guard == ProjectOutputGuard::Ok, !om && !os && !(ko && ir));
}

#[kani::proof]
fn verify_cli_project_user_pair_full_usize() {
    let n: usize = kani::any();
    assert_eq!(project_user_pair_enabled(n), n == 2);
}
