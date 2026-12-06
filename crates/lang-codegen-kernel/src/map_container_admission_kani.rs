use crate::map_container_admission::{
    MapValueKind, NullableHandleInnerKind, is_valid_map_value_kind, is_valid_nullable_handle_inner,
    is_valid_nullable_map_entry,
};

#[kani::proof]
fn verify_codegen_map_value_kind_iff_storable() {
    let is_shared_ref: bool = kani::any();
    let kind = if is_shared_ref {
        MapValueKind::SharedReference
    } else {
        MapValueKind::StorableOwner
    };
    assert_eq!(is_valid_map_value_kind(kind), !is_shared_ref);
}

#[kani::proof]
fn verify_codegen_nullable_map_entry_iff() {
    let valid_local: bool = kani::any();
    let overlaps: bool = kani::any();
    let unique: bool = kani::any();
    assert_eq!(
        is_valid_nullable_map_entry(valid_local, overlaps, unique),
        valid_local && !overlaps && unique
    );
}

#[kani::proof]
fn verify_codegen_nullable_handle_inner_iff() {
    let same_module: bool = kani::any();
    let defined: bool = kani::any();
    let kind = match kani::any::<u8>() % 3 {
        0 => NullableHandleInnerKind::HeapOwner,
        1 => NullableHandleInnerKind::SharedOwner,
        _ => NullableHandleInnerKind::Other,
    };
    let expected = same_module
        && defined
        && matches!(
            kind,
            NullableHandleInnerKind::HeapOwner | NullableHandleInnerKind::SharedOwner
        );
    assert_eq!(
        is_valid_nullable_handle_inner(same_module, defined, kind),
        expected
    );
}
