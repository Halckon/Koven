//! Pure admissibility rules for `MapContainer`, `nullable_maps`, and `NullableHandle`.

/// Storage category of a map container value type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapValueKind {
    /// Owning storable value type.
    StorableOwner,
    /// Borrowed shared reference (forbidden as map value).
    SharedReference,
}

/// Inner type category for `NullableHandle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NullableHandleInnerKind {
    /// Unique heap-allocated owner.
    HeapOwner,
    /// Reference-counted shared owner.
    SharedOwner,
    /// Any non-pointer-owner type.
    Other,
}

/// Returns `true` iff `kind` is an admissible `MapContainer` value kind.
pub const fn is_valid_map_value_kind(kind: MapValueKind) -> bool {
    matches!(kind, MapValueKind::StorableOwner)
}

/// Returns `true` iff a `nullable_maps` entry satisfies uniqueness and disjointness.
pub const fn is_valid_nullable_map_entry(
    valid_local_move_only: bool,
    overlaps_map_result: bool,
    inner_is_unique: bool,
) -> bool {
    valid_local_move_only && !overlaps_map_result && inner_is_unique
}

/// Returns `true` iff a `NullableHandle` inner type is a defined local pointer-like owner.
pub const fn is_valid_nullable_handle_inner(
    same_module: bool,
    defined: bool,
    kind: NullableHandleInnerKind,
) -> bool {
    same_module
        && defined
        && matches!(
            kind,
            NullableHandleInnerKind::HeapOwner | NullableHandleInnerKind::SharedOwner
        )
}
