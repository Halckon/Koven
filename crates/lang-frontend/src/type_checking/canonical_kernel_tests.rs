use super::canonical_kernel::{
    InternSlot, plan_intern_slot, suffix_split_counts, valid_entry_index,
};

#[test]
fn plan_intern_slot_reuses_existing_or_appends_at_tail() {
    assert_eq!(plan_intern_slot(Some(3), 10), InternSlot::Existing(3));
    assert_eq!(plan_intern_slot(None, 10), InternSlot::Append(10));
    assert_eq!(plan_intern_slot(None, 0), InternSlot::Append(0));
}

#[test]
fn suffix_split_counts_and_valid_entry_index_enforce_exact_bounds() {
    assert_eq!(suffix_split_counts(10, 4), Some((4, 6)));
    assert_eq!(suffix_split_counts(10, 10), Some((10, 0)));
    assert_eq!(suffix_split_counts(10, 0), Some((0, 10)));
    assert_eq!(suffix_split_counts(10, 11), None);

    assert_eq!(valid_entry_index(0, 1), Some(0));
    assert_eq!(valid_entry_index(1, 1), None);
    assert_eq!(valid_entry_index(0, 0), None);
}
