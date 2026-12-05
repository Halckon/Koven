use crate::bootstrap_paths::{
    BootstrapPathCheck, bootstrap_paths_pairwise_distinct, bootstrap_validate_state,
};

#[kani::proof]
fn verify_cli_bootstrap_paths_pairwise_distinct_exhaustive() {
    let a: bool = kani::any();
    let b: bool = kani::any();
    let c: bool = kani::any();
    assert_eq!(bootstrap_paths_pairwise_distinct(a, b, c), !a && !b && !c);
}

#[kani::proof]
fn verify_cli_bootstrap_validate_state_precedence_exhaustive() {
    let so: bool = kani::any();
    let se: bool = kani::any();
    let oe: bool = kani::any();
    let obj_exists: bool = kani::any();
    let exe_exists: bool = kani::any();

    let state = bootstrap_validate_state(so, se, oe, obj_exists, exe_exists);
    if so || se || oe {
        assert_eq!(state, BootstrapPathCheck::InvalidPaths);
    } else if obj_exists {
        assert_eq!(state, BootstrapPathCheck::ObjectExists);
    } else if exe_exists {
        assert_eq!(state, BootstrapPathCheck::ExecutableExists);
    } else {
        assert_eq!(state, BootstrapPathCheck::Ok);
    }
}

#[kani::proof]
fn verify_cli_bootstrap_validate_state_ok_iff_exhaustive() {
    let so: bool = kani::any();
    let se: bool = kani::any();
    let oe: bool = kani::any();
    let obj_exists: bool = kani::any();
    let exe_exists: bool = kani::any();

    let state = bootstrap_validate_state(so, se, oe, obj_exists, exe_exists);
    assert_eq!(
        state == BootstrapPathCheck::Ok,
        !so && !se && !oe && !obj_exists && !exe_exists
    );
}
