//! Pure classification of SSA MoveOnly type kinds for LLVM drop-glue dependency collection.

/// Normalized SSA type kind for runtime drop-glue collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropGlueTypeKind {
    /// Aggregate struct with field types.
    Aggregate,
    /// Tagged union with variant payload types.
    TaggedUnion,
    /// Heap-allocated owner (`Box`/class) with optional payload.
    HeapOwner,
    /// Reference-counted shared owner (`Rc`) with optional payload.
    SharedOwner,
    /// Pointer-like nullable handle.
    NullableHandle,
    /// Inline nullable representation.
    InlineNullable,
    /// Sequential container (`Array`/`List`/`MutableList`).
    SequentialContainer,
    /// Hash map container (`Map`/`MutableMap`).
    MapContainer,
    /// Owned UTF-8 string buffer.
    StringOwner,
    /// Sealed scoped owning callable (disposed via descriptor, not generic drop glue).
    ScopedOwningCallable,
    /// Opaque MoveOnly type.
    Opaque,
    /// Zero-sized nominal type.
    ZeroSized,
    /// Function pointer type.
    FunctionPointer,
    /// Borrowed callable view type.
    CallableView,
    /// Concrete closure environment with captures.
    ConcreteClosure,
    /// SPEC-0918 thread handle: joins, drops its result and frees the start packet.
    Thread,
    /// SPEC-0919 channel endpoint: releases the shared state and drains queued elements.
    ChannelEndpoint,
    /// SPEC-0927 socket handle: closes its descriptor; owns no heap memory or children.
    NetHandle,
    /// SPEC-1593 file handle: closes its descriptor; owns no heap memory or children.
    FileHandle,
    /// Borrowed range view.
    RangeView,
    /// Shared reference target.
    SharedReference,
    /// Primitive scalar (`Unit`/`Uninhabited`/`Boolean`/`Char`/`Float`/`Integer`) or unknown.
    PrimitiveOrUnknown,
}

/// Action required when collecting LLVM runtime drop-glue dependencies for a MoveOnly type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropGlueAction {
    /// Recurse into child types without marking `needs_free`.
    RecurseNoFree,
    /// Mark `needs_free` and recurse into child/payload types.
    FreeAndRecurse,
    /// Mark `needs_free` with no child types.
    FreeLeaf,
    /// Valid MoveOnly leaf requiring neither `free` nor recursion.
    NoOp,
    /// Unsupported MoveOnly type without generic LLVM drop glue.
    Unsupported,
    /// Invalid SSA: borrowed view or Copyable/unknown type entered drop-glue collection.
    InvalidSsa,
}

/// Classifies the runtime drop-glue collection action for a MoveOnly SSA type kind.
pub const fn classify_drop_glue_action(kind: DropGlueTypeKind) -> DropGlueAction {
    match kind {
        DropGlueTypeKind::Aggregate
        | DropGlueTypeKind::TaggedUnion
        | DropGlueTypeKind::NullableHandle
        | DropGlueTypeKind::InlineNullable
        | DropGlueTypeKind::ConcreteClosure => DropGlueAction::RecurseNoFree,
        DropGlueTypeKind::HeapOwner
        | DropGlueTypeKind::SharedOwner
        | DropGlueTypeKind::SequentialContainer
        | DropGlueTypeKind::MapContainer
        | DropGlueTypeKind::Thread
        | DropGlueTypeKind::ChannelEndpoint => DropGlueAction::FreeAndRecurse,
        DropGlueTypeKind::StringOwner => DropGlueAction::FreeLeaf,
        DropGlueTypeKind::ZeroSized
        | DropGlueTypeKind::FunctionPointer
        | DropGlueTypeKind::CallableView
        | DropGlueTypeKind::NetHandle
        | DropGlueTypeKind::FileHandle => DropGlueAction::NoOp,
        DropGlueTypeKind::ScopedOwningCallable | DropGlueTypeKind::Opaque => {
            DropGlueAction::Unsupported
        }
        DropGlueTypeKind::RangeView
        | DropGlueTypeKind::SharedReference
        | DropGlueTypeKind::PrimitiveOrUnknown => DropGlueAction::InvalidSsa,
    }
}

/// Returns true iff collecting drop glue for `kind` requires the runtime `free` symbol.
pub const fn drop_glue_needs_free(kind: DropGlueTypeKind) -> bool {
    matches!(
        classify_drop_glue_action(kind),
        DropGlueAction::FreeAndRecurse | DropGlueAction::FreeLeaf
    )
}
