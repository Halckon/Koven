use crate::runtime_drop_glue_gate::{
    DropGlueAction, DropGlueTypeKind, classify_drop_glue_action, drop_glue_needs_free,
};

#[test]
fn drop_glue_classification_covers_all_categories() {
    assert_eq!(
        classify_drop_glue_action(DropGlueTypeKind::Aggregate),
        DropGlueAction::RecurseNoFree
    );
    assert_eq!(
        classify_drop_glue_action(DropGlueTypeKind::HeapOwner),
        DropGlueAction::FreeAndRecurse
    );
    assert_eq!(
        classify_drop_glue_action(DropGlueTypeKind::StringOwner),
        DropGlueAction::FreeLeaf
    );
    assert_eq!(
        classify_drop_glue_action(DropGlueTypeKind::ZeroSized),
        DropGlueAction::NoOp
    );
    assert_eq!(
        classify_drop_glue_action(DropGlueTypeKind::Opaque),
        DropGlueAction::Unsupported
    );
    assert_eq!(
        classify_drop_glue_action(DropGlueTypeKind::RangeView),
        DropGlueAction::InvalidSsa
    );
    assert!(drop_glue_needs_free(DropGlueTypeKind::MapContainer));
    assert!(drop_glue_needs_free(DropGlueTypeKind::StringOwner));
    assert!(!drop_glue_needs_free(DropGlueTypeKind::ConcreteClosure));
    // SPEC-0918: a thread handle frees its start packet after joining.
    assert_eq!(
        classify_drop_glue_action(DropGlueTypeKind::Thread),
        DropGlueAction::FreeAndRecurse
    );
    // SPEC-0919: an endpoint may free the shared state and drains (drops) queued elements.
    assert_eq!(
        classify_drop_glue_action(DropGlueTypeKind::ChannelEndpoint),
        DropGlueAction::FreeAndRecurse
    );
    // SPEC-0927: a socket handle closes its descriptor; nothing to free or recurse into.
    assert_eq!(
        classify_drop_glue_action(DropGlueTypeKind::NetHandle),
        DropGlueAction::NoOp
    );
    assert!(!drop_glue_needs_free(DropGlueTypeKind::NetHandle));
    // SPEC-1593: a file handle closes its descriptor the same way.
    assert_eq!(
        classify_drop_glue_action(DropGlueTypeKind::FileHandle),
        DropGlueAction::NoOp
    );
    assert!(!drop_glue_needs_free(DropGlueTypeKind::FileHandle));
}
