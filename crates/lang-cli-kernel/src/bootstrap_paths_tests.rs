use crate::bootstrap_paths::{
    BootstrapPathCheck, bootstrap_paths_pairwise_distinct, bootstrap_validate_state,
};

#[test]
fn bootstrap_path_validation_enforces_precedence() {
    assert!(bootstrap_paths_pairwise_distinct(false, false, false));
    assert!(!bootstrap_paths_pairwise_distinct(true, false, false));
    assert_eq!(
        bootstrap_validate_state(true, false, false, true, true),
        BootstrapPathCheck::InvalidPaths
    );
    assert_eq!(
        bootstrap_validate_state(false, false, false, true, true),
        BootstrapPathCheck::ObjectExists
    );
    assert_eq!(
        bootstrap_validate_state(false, false, false, false, true),
        BootstrapPathCheck::ExecutableExists
    );
    assert_eq!(
        bootstrap_validate_state(false, false, false, false, false),
        BootstrapPathCheck::Ok
    );
}
