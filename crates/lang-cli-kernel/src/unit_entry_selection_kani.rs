use crate::unit_entry_selection::{
    ProjectEntryDecision, SingleEntryDecision, decide_project_entry, decide_single_entry,
};

#[kani::proof]
fn verify_cli_single_entry_decision_full_usize() {
    let explicit: bool = kani::any();
    let total: usize = kani::any();
    let valid: usize = kani::any();
    let d = decide_single_entry(explicit, total, valid);

    if total == 0 {
        assert_eq!(d, SingleEntryDecision::Missing);
    } else if explicit {
        assert_eq!(d == SingleEntryDecision::SelectSingle, total == 1);
    } else {
        assert_eq!(d == SingleEntryDecision::SelectSingle, valid == 1);
    }
}

#[kani::proof]
fn verify_cli_project_entry_decision_full_usize() {
    let pkg: bool = kani::any();
    let total: usize = kani::any();
    let vis: usize = kani::any();
    let valid: usize = kani::any();
    let d = decide_project_entry(pkg, total, vis, valid);

    assert_eq!(
        d == ProjectEntryDecision::SelectSingle,
        pkg && total > 0 && vis > 0 && valid == 1
    );
}

#[kani::proof]
fn verify_cli_project_entry_precedence_full_usize() {
    let pkg: bool = kani::any();
    let total: usize = kani::any();
    let vis: usize = kani::any();
    let valid: usize = kani::any();
    let d = decide_project_entry(pkg, total, vis, valid);

    if !pkg || total == 0 {
        assert_eq!(d, ProjectEntryDecision::Missing);
    } else if vis == 0 {
        assert_eq!(d, ProjectEntryDecision::Inaccessible);
    } else if valid == 0 {
        assert_eq!(d, ProjectEntryDecision::InvalidShape);
    } else if valid >= 2 {
        assert_eq!(d, ProjectEntryDecision::Ambiguous(valid));
    }
}
