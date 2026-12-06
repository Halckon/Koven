use super::e2_occurrence_bounds::{
    OccurrenceArity, caller_slot_in_bounds, classify_occurrence_arity, occurrence_arity_count,
    pair_binding_bijective,
};

#[test]
fn occurrence_bounds_examples() {
    assert_eq!(classify_occurrence_arity(0), None);
    assert_eq!(classify_occurrence_arity(1), Some(OccurrenceArity::Single));
    assert_eq!(classify_occurrence_arity(2), Some(OccurrenceArity::Pair));
    assert_eq!(classify_occurrence_arity(3), None);
    assert_eq!(occurrence_arity_count(OccurrenceArity::Single), 1);
    assert_eq!(occurrence_arity_count(OccurrenceArity::Pair), 2);
    assert!(pair_binding_bijective(true, true));
    assert!(pair_binding_bijective(false, false));
    assert!(!pair_binding_bijective(true, false));
    assert!(caller_slot_in_bounds(0, OccurrenceArity::Single, true));
    assert!(!caller_slot_in_bounds(1, OccurrenceArity::Single, true));
    assert!(caller_slot_in_bounds(1, OccurrenceArity::Pair, true));
}
