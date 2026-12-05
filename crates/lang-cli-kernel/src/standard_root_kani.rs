use crate::standard_root::{select_first_free_suffix_in_mask, standard_root_candidate_count};

#[kani::proof]
fn verify_cli_standard_root_candidate_bound_full_usize() {
    let occupied: usize = kani::any();
    let count = standard_root_candidate_count(occupied);
    assert!(count >= 1);
    if occupied < usize::MAX {
        assert_eq!(count, occupied + 1);
        assert!(count > occupied);
    }
}

#[kani::proof]
#[kani::unwind(18)]
fn verify_cli_standard_root_first_free_pigeonhole_u16() {
    let mask_u16: u16 = kani::any();
    let occupied = mask_u16.count_ones() as usize;
    let candidates = standard_root_candidate_count(occupied);
    if occupied < 16 {
        let chosen = select_first_free_suffix_in_mask(u64::from(mask_u16), candidates);
        assert!(chosen.is_some());
        let idx = chosen.unwrap();
        assert!(idx < candidates);
        assert_eq!(u64::from(mask_u16) & (1_u64 << idx), 0);
    }
}

#[kani::proof]
#[kani::unwind(10)]
fn verify_cli_standard_root_first_free_minimal_prefix() {
    let mask: u8 = kani::any();
    let candidates: usize = kani::any();
    kani::assume(candidates <= 8);
    if let Some(idx) = select_first_free_suffix_in_mask(u64::from(mask), candidates) {
        assert!(idx < candidates);
        assert_eq!(u64::from(mask) & (1_u64 << idx), 0);
        let mut prev = 0;
        while prev < idx {
            assert_ne!(u64::from(mask) & (1_u64 << prev), 0);
            prev += 1;
        }
    }
}
