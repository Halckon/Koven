//! ADR-0033 inline nullable niche classification and integer-range endpoint width rules.

/// Structural category of a defined SSA type for ADR-0033 inline nullable representation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InlineNullableInnerKind {
    /// `Boolean`, `Char`, `Float32`, `Float64`, `Integer`, `Uninhabited`, or `Unit` (SPEC-0778).
    ScalarOrUninhabited,
    /// `Aggregate` without a presence payload.
    Aggregate,
    /// `TaggedUnion`.
    TaggedUnion,
    /// `StringOwner` or `SequentialContainer` (carries a non-null data pointer niche).
    NichePointerOwner,
    /// Any other SSA type (pointer-like owners, references, closures, etc.).
    Unsupported,
}

/// Returns `Some(uses_niche)` when `inner` may carry an ADR-0033 inline nullable wrapper,
/// or `None` when unsupported (or when an aggregate already carries a presence payload).
#[must_use]
pub const fn classify_inline_nullable_niche(
    kind: InlineNullableInnerKind,
    has_presence_payload: bool,
) -> Option<bool> {
    match kind {
        InlineNullableInnerKind::ScalarOrUninhabited | InlineNullableInnerKind::TaggedUnion => {
            Some(false)
        }
        InlineNullableInnerKind::Aggregate => {
            if has_presence_payload {
                None
            } else {
                Some(false)
            }
        }
        InlineNullableInnerKind::NichePointerOwner => Some(true),
        InlineNullableInnerKind::Unsupported => None,
    }
}

/// Returns `true` iff `endpoint` is a signed 32-bit or 64-bit integer type suitable for `$integer.range`.
#[must_use]
pub const fn is_valid_integer_range_endpoint(is_signed_int: bool, bits: u16) -> bool {
    is_signed_int && (bits == 32 || bits == 64)
}
