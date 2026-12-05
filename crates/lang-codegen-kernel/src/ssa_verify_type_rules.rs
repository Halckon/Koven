//! SSA type verification boundary predicates: integer bit-width, callable signature shape,
//! and supported Hashable map key kinds.

/// Failure classification for callable signature shape validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CallableSignatureShapeError {
    /// Signature declared more than one return type.
    TooManyReturns,
    /// Non-returning callable declared a return type.
    NeverReturnsWithResult,
}

/// Abstracted map key type category for `MapContainer` validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MapKeyKind {
    /// UTF-8 `String` owner.
    StringOwner,
    /// `Boolean`.
    Boolean,
    /// `Char`.
    Char,
    /// Signed 32-bit `Int`.
    SignedInt32,
    /// Any other type kind.
    Other,
}

/// Returns `true` iff an SSA integer type bit-width is within `1..=128`.
#[must_use]
pub const fn is_valid_integer_bits(bits: u16) -> bool {
    bits >= 1 && bits <= 128
}

/// Checks callable signature return count and non-returning consistency.
pub const fn check_callable_signature_shape(
    return_count: usize,
    never_returns: bool,
) -> Result<(), CallableSignatureShapeError> {
    if return_count > 1 {
        Err(CallableSignatureShapeError::TooManyReturns)
    } else if never_returns && return_count > 0 {
        Err(CallableSignatureShapeError::NeverReturnsWithResult)
    } else {
        Ok(())
    }
}

/// Returns `true` iff `kind` has a supported Hashable map key representation.
#[must_use]
pub const fn is_supported_map_key_kind(kind: MapKeyKind) -> bool {
    matches!(
        kind,
        MapKeyKind::StringOwner | MapKeyKind::Boolean | MapKeyKind::Char | MapKeyKind::SignedInt32
    )
}
