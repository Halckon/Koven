use crate::inline_nullable_niche::{
    InlineNullableInnerKind, classify_inline_nullable_niche, is_valid_integer_range_endpoint,
};

#[test]
fn niche_and_integer_range_rules() {
    assert_eq!(
        classify_inline_nullable_niche(InlineNullableInnerKind::ScalarOrUninhabited, false),
        Some(false)
    );
    assert_eq!(
        classify_inline_nullable_niche(InlineNullableInnerKind::Aggregate, false),
        Some(false)
    );
    assert_eq!(
        classify_inline_nullable_niche(InlineNullableInnerKind::Aggregate, true),
        None
    );
    assert_eq!(
        classify_inline_nullable_niche(InlineNullableInnerKind::NichePointerOwner, false),
        Some(true)
    );
    assert_eq!(
        classify_inline_nullable_niche(InlineNullableInnerKind::Unsupported, false),
        None
    );

    assert!(is_valid_integer_range_endpoint(true, 32));
    assert!(is_valid_integer_range_endpoint(true, 64));
    assert!(!is_valid_integer_range_endpoint(false, 32));
    assert!(!is_valid_integer_range_endpoint(true, 16));
}
