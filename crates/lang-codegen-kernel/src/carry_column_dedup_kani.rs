use crate::carry_column_dedup::{
    CarryColumnChoice, next_column_count, resolve_carry_column_choice,
};

#[kani::proof]
fn verify_codegen_carry_column_reused_preserves_len() {
    let idx: usize = kani::any();
    let len: usize = kani::any();
    kani::assume(idx < len);
    let choice = resolve_carry_column_choice(Some(idx), len);
    assert_eq!(choice, CarryColumnChoice::Reused(idx));
    assert_eq!(choice.index(), idx);
    assert_eq!(next_column_count(choice, len), len);
}

#[kani::proof]
fn verify_codegen_carry_column_added_increments_len() {
    let len: usize = kani::any();
    kani::assume(len < usize::MAX);
    let choice = resolve_carry_column_choice(None, len);
    assert_eq!(choice, CarryColumnChoice::Added(len));
    assert_eq!(choice.index(), len);
    let next = next_column_count(choice, len);
    assert_eq!(next, len + 1);
    assert!(choice.index() < next);
}

#[kani::proof]
fn verify_codegen_carry_column_index_matches_variant() {
    let has_match: bool = kani::any();
    let idx: usize = kani::any();
    let len: usize = kani::any();
    let choice = resolve_carry_column_choice(if has_match { Some(idx) } else { None }, len);
    match choice {
        CarryColumnChoice::Reused(i) => {
            assert!(has_match);
            assert_eq!(i, idx);
        }
        CarryColumnChoice::Added(i) => {
            assert!(!has_match);
            assert_eq!(i, len);
        }
    }
}
