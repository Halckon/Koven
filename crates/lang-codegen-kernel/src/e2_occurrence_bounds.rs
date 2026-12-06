//! Bounded two-source E2 occurrence arity and caller-key bijection predicates.

/// Bounded occurrence arity admitted by `e2_occurrences::Occurrences`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OccurrenceArity {
    /// Exactly one call occurrence.
    Single,
    /// Exactly two call occurrences.
    Pair,
}

/// Classifies a vector length into a bounded `OccurrenceArity` (`1` or `2` only).
#[must_use]
pub const fn classify_occurrence_arity(len: usize) -> Option<OccurrenceArity> {
    match len {
        1 => Some(OccurrenceArity::Single),
        2 => Some(OccurrenceArity::Pair),
        _ => None,
    }
}

/// Returns the exact number of occurrences represented by `arity`.
#[must_use]
pub const fn occurrence_arity_count(arity: OccurrenceArity) -> usize {
    match arity {
        OccurrenceArity::Single => 1,
        OccurrenceArity::Pair => 2,
    }
}

/// Enforces the bidirectional key-to-function invariant: repeated keys must reuse the same
/// function id, and distinct keys cannot alias the same function id.
#[must_use]
pub const fn pair_binding_bijective(same_key: bool, same_id: bool) -> bool {
    same_key == same_id
}

/// Validates a caller slot lookup index against `arity` and key match.
#[must_use]
pub const fn caller_slot_in_bounds(index: usize, arity: OccurrenceArity, keys_match: bool) -> bool {
    index < occurrence_arity_count(arity) && keys_match
}
