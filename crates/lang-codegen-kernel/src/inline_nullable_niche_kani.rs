use crate::inline_nullable_niche::{
    InlineNullableInnerKind, classify_inline_nullable_niche, is_valid_integer_range_endpoint,
};

#[kani::proof]
fn verify_codegen_niche_true_iff_niche_pointer_owner_exhaustive() {
    let kind_idx: u8 = kani::any();
    kani::assume(kind_idx < 5);
    let kind = match kind_idx {
        0 => InlineNullableInnerKind::ScalarOrUninhabited,
        1 => InlineNullableInnerKind::Aggregate,
        2 => InlineNullableInnerKind::TaggedUnion,
        3 => InlineNullableInnerKind::NichePointerOwner,
        _ => InlineNullableInnerKind::Unsupported,
    };
    let has_presence: bool = kani::any();
    let res = classify_inline_nullable_niche(kind, has_presence);
    assert!((res == Some(true)) == (kind == InlineNullableInnerKind::NichePointerOwner));
}

#[kani::proof]
fn verify_codegen_niche_presence_aggregate_rejected_exhaustive() {
    assert!(classify_inline_nullable_niche(InlineNullableInnerKind::Aggregate, true).is_none());
    assert!(
        classify_inline_nullable_niche(InlineNullableInnerKind::Aggregate, false) == Some(false)
    );
}

#[kani::proof]
fn verify_codegen_integer_range_endpoint_full_u16() {
    let signed: bool = kani::any();
    let bits: u16 = kani::any();
    assert!(
        is_valid_integer_range_endpoint(signed, bits) == (signed && (bits == 32 || bits == 64))
    );
}
