//! Kani 有界模型检验 harness：在全 `usize` 符号域上验证 `canonical_kernel` 的槽位规划、后缀截断计数与索引边界门禁。

use super::canonical_kernel::{
    InternSlot, plan_intern_slot, suffix_split_counts, valid_entry_index,
};

#[kani::proof]
fn verify_plan_intern_slot_full_usize_domain() {
    let has_existing: bool = kani::any();
    let existing: usize = kani::any();
    let current_len: usize = kani::any();

    let input = if has_existing { Some(existing) } else { None };
    let slot = plan_intern_slot(input, current_len);

    if has_existing {
        assert_eq!(slot, InternSlot::Existing(existing));
    } else {
        assert_eq!(slot, InternSlot::Append(current_len));
    }
}

#[kani::proof]
fn verify_suffix_split_counts_full_usize_domain() {
    let current_len: usize = kani::any();
    let checkpoint: usize = kani::any();

    let res = suffix_split_counts(current_len, checkpoint);

    if checkpoint <= current_len {
        let Some((retained, removed)) = res else {
            panic!("checkpoint <= current_len must produce Some");
        };
        assert_eq!(retained, checkpoint);
        assert_eq!(removed, current_len - checkpoint);
        assert_eq!(retained + removed, current_len);
    } else {
        assert_eq!(res, None);
    }
}

#[kani::proof]
fn verify_valid_entry_index_full_usize_domain() {
    let index: usize = kani::any();
    let len: usize = kani::any();

    let res = valid_entry_index(index, len);
    if index < len {
        assert_eq!(res, Some(index));
    } else {
        assert_eq!(res, None);
    }
}
