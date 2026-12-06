//! Pure admissibility rules for `CallableView` parameters, returns, and storage slots.

/// Parameter passing category checked for `CallableView` arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallableViewParamKind {
    /// Borrowed shared loan parameter (`&view`).
    SharedLoan,
    /// Borrowed exclusive loan parameter (`inout view`).
    ExclusiveLoan,
    /// Owned value parameter.
    Value,
    /// Place parameter.
    Place,
}

/// Storage or signature slot checked for `CallableView` embedding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallableViewSlotKind {
    /// Function or callable signature return position.
    Return,
    /// Aggregate struct/tuple field.
    AggregateField,
    /// Tagged union variant payload.
    TaggedUnionVariant,
    /// Sequential container element.
    SequentialElement,
    /// Map container key or value.
    MapKeyOrValue,
    /// Nullable handle or inline nullable inner type.
    NullableInner,
    /// Heap owner payload.
    HeapOwnerPayload,
    /// Shared owner payload.
    SharedOwnerPayload,
    /// Owned closure capture.
    OwnedClosureCapture,
    /// Shared closure capture.
    SharedClosureCapture,
}

/// Returns `true` iff a `CallableView` may cross a parameter or entity in `kind` position.
pub const fn is_callable_view_param_allowed(kind: CallableViewParamKind) -> bool {
    matches!(kind, CallableViewParamKind::SharedLoan)
}

/// Returns `true` iff a `CallableView` may appear in a return position (always `false`).
pub const fn is_callable_view_return_allowed() -> bool {
    false
}

/// Returns `true` iff a `CallableView` may be stored in `slot` (only shared closure captures).
pub const fn is_callable_view_slot_allowed(slot: CallableViewSlotKind) -> bool {
    matches!(slot, CallableViewSlotKind::SharedClosureCapture)
}
