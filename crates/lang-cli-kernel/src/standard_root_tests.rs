use crate::standard_root::{select_first_free_suffix_in_mask, standard_root_candidate_count};

#[test]
fn standard_root_candidate_count_and_first_free_suffix() {
    assert_eq!(standard_root_candidate_count(0), 1);
    assert_eq!(standard_root_candidate_count(3), 4);
    assert_eq!(select_first_free_suffix_in_mask(0b0000, 1), Some(0));
    assert_eq!(select_first_free_suffix_in_mask(0b0001, 2), Some(1));
    assert_eq!(select_first_free_suffix_in_mask(0b0111, 4), Some(3));
    assert_eq!(select_first_free_suffix_in_mask(0b1111, 4), None);
}
