use super::cleanup_condition::CleanupConditionId;
use super::cleanup_condition_kernel::{
    reduce_combine_terminal, uniform_branch_target, valid_branch_selection,
    when_alternative_branch_index,
};

#[test]
fn reduce_combine_terminal_preserves_boolean_laws() {
    let c2 = CleanupConditionId::from_raw_for_verification(2);
    let c3 = CleanupConditionId::from_raw_for_verification(3);

    // Conjunction
    assert_eq!(
        reduce_combine_terminal(CleanupConditionId::NEVER, c2, true),
        Some(CleanupConditionId::NEVER)
    );
    assert_eq!(
        reduce_combine_terminal(CleanupConditionId::ALWAYS, c2, true),
        Some(c2)
    );
    assert_eq!(reduce_combine_terminal(c2, c2, true), Some(c2));
    assert_eq!(reduce_combine_terminal(c2, c3, true), None);

    // Disjunction
    assert_eq!(
        reduce_combine_terminal(CleanupConditionId::ALWAYS, c2, false),
        Some(CleanupConditionId::ALWAYS)
    );
    assert_eq!(
        reduce_combine_terminal(CleanupConditionId::NEVER, c2, false),
        Some(c2)
    );
    assert_eq!(reduce_combine_terminal(c2, c2, false), Some(c2));
    assert_eq!(reduce_combine_terminal(c2, c3, false), None);
}

#[test]
fn uniform_branch_target_and_selection_bounds() {
    let c2 = CleanupConditionId::from_raw_for_verification(2);
    let c3 = CleanupConditionId::from_raw_for_verification(3);

    assert_eq!(uniform_branch_target(&[]), None);
    assert_eq!(uniform_branch_target(&[c2, c2, c2]), Some(c2));
    assert_eq!(uniform_branch_target(&[c2, c3, c2]), None);

    assert!(valid_branch_selection(0, 2));
    assert!(!valid_branch_selection(2, 2));
    assert_eq!(when_alternative_branch_index(true), 0);
    assert_eq!(when_alternative_branch_index(false), 1);
}
