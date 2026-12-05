use crate::unit_entry_selection::{
    ProjectEntryDecision, SingleEntryDecision, decide_project_entry, decide_single_entry,
};

#[test]
fn unit_entry_selection_precedence_and_counts() {
    assert_eq!(
        decide_single_entry(true, 0, 0),
        SingleEntryDecision::Missing
    );
    assert_eq!(
        decide_single_entry(true, 1, 0),
        SingleEntryDecision::SelectSingle
    );
    assert_eq!(
        decide_single_entry(true, 2, 1),
        SingleEntryDecision::Ambiguous(2)
    );
    assert_eq!(
        decide_single_entry(false, 1, 0),
        SingleEntryDecision::InvalidConventionalShape
    );
    assert_eq!(
        decide_single_entry(false, 2, 1),
        SingleEntryDecision::SelectSingle
    );

    assert_eq!(
        decide_project_entry(false, 1, 1, 1),
        ProjectEntryDecision::Missing
    );
    assert_eq!(
        decide_project_entry(true, 2, 0, 0),
        ProjectEntryDecision::Inaccessible
    );
    assert_eq!(
        decide_project_entry(true, 2, 1, 0),
        ProjectEntryDecision::InvalidShape
    );
    assert_eq!(
        decide_project_entry(true, 2, 2, 1),
        ProjectEntryDecision::SelectSingle
    );
    assert_eq!(
        decide_project_entry(true, 2, 2, 2),
        ProjectEntryDecision::Ambiguous(2)
    );
}
