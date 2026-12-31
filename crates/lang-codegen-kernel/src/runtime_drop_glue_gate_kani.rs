use crate::runtime_drop_glue_gate::{
    DropGlueAction, DropGlueTypeKind, classify_drop_glue_action, drop_glue_needs_free,
};

fn any_kind() -> DropGlueTypeKind {
    match kani::any::<u8>() % 22 {
        0 => DropGlueTypeKind::Aggregate,
        1 => DropGlueTypeKind::TaggedUnion,
        2 => DropGlueTypeKind::HeapOwner,
        3 => DropGlueTypeKind::SharedOwner,
        4 => DropGlueTypeKind::NullableHandle,
        5 => DropGlueTypeKind::InlineNullable,
        6 => DropGlueTypeKind::SequentialContainer,
        7 => DropGlueTypeKind::MapContainer,
        8 => DropGlueTypeKind::StringOwner,
        9 => DropGlueTypeKind::ScopedOwningCallable,
        10 => DropGlueTypeKind::Opaque,
        11 => DropGlueTypeKind::ZeroSized,
        12 => DropGlueTypeKind::FunctionPointer,
        13 => DropGlueTypeKind::CallableView,
        14 => DropGlueTypeKind::ConcreteClosure,
        15 => DropGlueTypeKind::RangeView,
        16 => DropGlueTypeKind::SharedReference,
        17 => DropGlueTypeKind::Thread,
        18 => DropGlueTypeKind::ChannelEndpoint,
        19 => DropGlueTypeKind::NetHandle,
        20 => DropGlueTypeKind::FileHandle,
        _ => DropGlueTypeKind::PrimitiveOrUnknown,
    }
}

#[kani::proof]
fn verify_codegen_drop_glue_needs_free_iff() {
    let kind = any_kind();
    assert_eq!(
        drop_glue_needs_free(kind),
        matches!(
            kind,
            DropGlueTypeKind::HeapOwner
                | DropGlueTypeKind::SharedOwner
                | DropGlueTypeKind::SequentialContainer
                | DropGlueTypeKind::MapContainer
                | DropGlueTypeKind::StringOwner
                | DropGlueTypeKind::Thread
                | DropGlueTypeKind::ChannelEndpoint
        )
    );
}

#[kani::proof]
fn verify_codegen_drop_glue_borrowed_and_primitive_invalid() {
    let kind = any_kind();
    let is_invalid = matches!(
        kind,
        DropGlueTypeKind::RangeView
            | DropGlueTypeKind::SharedReference
            | DropGlueTypeKind::PrimitiveOrUnknown
    );
    assert_eq!(
        classify_drop_glue_action(kind) == DropGlueAction::InvalidSsa,
        is_invalid
    );
}

#[kani::proof]
fn verify_codegen_drop_glue_unsupported_exact() {
    let kind = any_kind();
    assert_eq!(
        classify_drop_glue_action(kind) == DropGlueAction::Unsupported,
        matches!(
            kind,
            DropGlueTypeKind::ScopedOwningCallable | DropGlueTypeKind::Opaque
        )
    );
}
