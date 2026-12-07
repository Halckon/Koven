//! Pure admissibility rules for `RangeView` storage slots, callable signatures, and source lists.

/// Storage or signature slot checked for `RangeView` embedding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeViewSlotKind {
    /// Aggregate struct/tuple field.
    AggregateField,
    /// Sequential container element.
    SequentialElement,
    /// Map container key or value.
    MapKeyOrValue,
    /// Shared reference target.
    SharedReferenceTarget,
    /// Shared owner payload.
    SharedOwnerPayload,
    /// Concrete closure capture (owned or shared).
    ClosureCapture,
    /// Owned value parameter or return in a callable signature.
    CallableSignatureValueOrReturn,
    /// Non-embedding / permitted position.
    Other,
}

/// Returns `true` iff storing or passing a `RangeView` in `slot` is forbidden.
pub const fn is_range_view_slot_forbidden(slot: RangeViewSlotKind) -> bool {
    !matches!(slot, RangeViewSlotKind::Other)
}

/// Returns `true` iff a `RangeView` source is a defined local `List`.
pub const fn is_valid_range_source(source_is_local_list: bool) -> bool {
    source_is_local_list
}
