use super::definition_kernel::{
    RenameTargetArity, classify_rename_target_arity, should_include_reference,
    span_at_right_boundary, span_strictly_contains,
};

#[test]
fn span_matching_and_arity_gate_cover_boundaries() {
    assert!(span_strictly_contains(2, 5, 2));
    assert!(span_strictly_contains(2, 5, 4));
    assert!(!span_strictly_contains(2, 5, 5));
    assert!(span_at_right_boundary(2, 5, 5));
    assert!(!span_at_right_boundary(5, 5, 5));
    assert!(!span_strictly_contains(5, 5, 5));

    assert_eq!(classify_rename_target_arity(0), RenameTargetArity::Empty);
    assert_eq!(classify_rename_target_arity(1), RenameTargetArity::Single);
    assert_eq!(
        classify_rename_target_arity(2),
        RenameTargetArity::SharedOverload
    );

    assert!(should_include_reference(true, true));
    assert!(!should_include_reference(false, true));
    assert!(should_include_reference(false, false));
}
