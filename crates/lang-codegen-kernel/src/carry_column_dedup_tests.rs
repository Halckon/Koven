use crate::carry_column_dedup::{
    CarryColumnChoice, next_column_count, resolve_carry_column_choice,
};

#[test]
fn carry_column_choice_rules() {
    let reused = resolve_carry_column_choice(Some(2), 5);
    assert_eq!(reused, CarryColumnChoice::Reused(2));
    assert_eq!(reused.index(), 2);
    assert_eq!(next_column_count(reused, 5), 5);

    let added = resolve_carry_column_choice(None, 5);
    assert_eq!(added, CarryColumnChoice::Added(5));
    assert_eq!(added.index(), 5);
    assert_eq!(next_column_count(added, 5), 6);
}
