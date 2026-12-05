use crate::project_args::{
    ProjectBuildArgsKind, ProjectRunArgsKind, classify_project_build_args,
    classify_project_run_args, status_after_project_cleanup,
};

#[test]
fn project_build_and_run_classification_matches_fixed_arity() {
    assert_eq!(
        classify_project_build_args(6, true, true, true, true, true, true),
        ProjectBuildArgsKind::Valid
    );
    assert_eq!(
        classify_project_build_args(5, true, true, true, true, true, true),
        ProjectBuildArgsKind::InvalidUsage
    );
    assert_eq!(
        classify_project_build_args(6, true, false, true, true, true, true),
        ProjectBuildArgsKind::InvalidUsage
    );

    assert_eq!(
        classify_project_run_args(4, true, true, true, true),
        ProjectRunArgsKind::Valid
    );
    assert_eq!(
        classify_project_run_args(3, true, true, true, true),
        ProjectRunArgsKind::InvalidUsage
    );
    assert_eq!(
        classify_project_run_args(4, true, true, true, false),
        ProjectRunArgsKind::InvalidUsage
    );
}

#[test]
fn project_cleanup_upgrades_zero_to_one_and_keeps_nonzero() {
    assert_eq!(status_after_project_cleanup(0, true), 0);
    assert_eq!(status_after_project_cleanup(0, false), 1);
    assert_eq!(status_after_project_cleanup(7, false), 7);
}
