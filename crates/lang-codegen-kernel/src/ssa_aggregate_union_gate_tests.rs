use crate::ssa_aggregate_union_gate::{
    CompositeOwnership, derive_composite_ownership, is_valid_aggregate_ownership,
    is_valid_tagged_union_header,
};

#[test]
fn aggregate_and_union_ownership_rules() {
    assert_eq!(
        derive_composite_ownership(false),
        CompositeOwnership::Copyable
    );
    assert_eq!(
        derive_composite_ownership(true),
        CompositeOwnership::MoveOnly
    );
    assert!(is_valid_aggregate_ownership(
        CompositeOwnership::Copyable,
        false
    ));
    assert!(!is_valid_aggregate_ownership(
        CompositeOwnership::Copyable,
        true
    ));
    assert!(is_valid_tagged_union_header(
        2,
        CompositeOwnership::MoveOnly,
        true
    ));
    assert!(!is_valid_tagged_union_header(
        0,
        CompositeOwnership::Copyable,
        false
    ));
}
