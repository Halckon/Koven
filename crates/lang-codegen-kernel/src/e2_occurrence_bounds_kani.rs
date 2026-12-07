use super::e2_occurrence_bounds::{
    OccurrenceArity, caller_slot_in_bounds, classify_occurrence_arity, occurrence_arity_count,
    pair_binding_bijective,
};

#[kani::proof]
fn verify_codegen_e2_occurrence_arity_full_usize() {
    let len: usize = kani::any();
    match classify_occurrence_arity(len) {
        Some(arity) => {
            assert!(len == 1 || len == 2);
            assert_eq!(occurrence_arity_count(arity), len);
        }
        None => {
            assert!(len == 0 || len >= 3);
        }
    }
}

#[kani::proof]
fn verify_codegen_e2_pair_bijective_exhaustive() {
    let k: bool = kani::any();
    let id: bool = kani::any();
    assert_eq!(pair_binding_bijective(k, id), k == id);
}

#[kani::proof]
fn verify_codegen_e2_caller_slot_bounds_full_usize() {
    let idx: usize = kani::any();
    let is_pair: bool = kani::any();
    let keys_match: bool = kani::any();
    let arity = if is_pair {
        OccurrenceArity::Pair
    } else {
        OccurrenceArity::Single
    };
    let bound = if is_pair { 2 } else { 1 };
    assert_eq!(
        caller_slot_in_bounds(idx, arity, keys_match),
        idx < bound && keys_match
    );
}
