use crate::d10_output_locator::{
    D10OutputInitialCheck, D10OutputResolvedCheck, classify_d10_output_initial,
    classify_d10_output_resolved,
};

#[kani::proof]
fn verify_cli_d10_output_initial_proceed_iff_exhaustive() {
    let exists: bool = kani::any();
    let not_found: bool = kani::any();
    let has_name: bool = kani::any();
    assert!(
        (classify_d10_output_initial(exists, not_found, has_name)
            == D10OutputInitialCheck::ProceedToParent)
            == (!exists && not_found && has_name)
    );
}

#[kani::proof]
fn verify_cli_d10_output_resolved_ok_iff_exhaustive() {
    let parent_is_dir: bool = kani::any();
    let overlaps_source: bool = kani::any();
    let final_exists: bool = kani::any();
    let final_not_found: bool = kani::any();
    assert!(
        (classify_d10_output_resolved(
            parent_is_dir,
            overlaps_source,
            final_exists,
            final_not_found
        ) == D10OutputResolvedCheck::Ok)
            == (parent_is_dir && !overlaps_source && !final_exists && final_not_found)
    );
}

#[kani::proof]
fn verify_cli_d10_output_overlap_always_rejected_when_dir_exhaustive() {
    let final_exists: bool = kani::any();
    let final_not_found: bool = kani::any();
    assert!(
        classify_d10_output_resolved(true, true, final_exists, final_not_found)
            == D10OutputResolvedCheck::OverlapsSource
    );
}
