use crate::map_container_admission::{
    MapValueKind, NullableHandleInnerKind, is_valid_map_value_kind, is_valid_nullable_handle_inner,
    is_valid_nullable_map_entry,
};

#[test]
fn map_and_nullable_handle_rules() {
    assert!(is_valid_map_value_kind(MapValueKind::StorableOwner));
    assert!(!is_valid_map_value_kind(MapValueKind::SharedReference));

    assert!(is_valid_nullable_map_entry(true, false, true));
    assert!(!is_valid_nullable_map_entry(false, false, true));
    assert!(!is_valid_nullable_map_entry(true, true, true));
    assert!(!is_valid_nullable_map_entry(true, false, false));

    assert!(is_valid_nullable_handle_inner(
        true,
        true,
        NullableHandleInnerKind::HeapOwner
    ));
    assert!(is_valid_nullable_handle_inner(
        true,
        true,
        NullableHandleInnerKind::SharedOwner
    ));
    assert!(!is_valid_nullable_handle_inner(
        true,
        true,
        NullableHandleInnerKind::Other
    ));
    assert!(!is_valid_nullable_handle_inner(
        false,
        true,
        NullableHandleInnerKind::HeapOwner
    ));
}
