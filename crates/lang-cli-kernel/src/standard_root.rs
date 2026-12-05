//! 标准源根名称避让鸽巢上界与首个空闲后缀选择纯内核（SPEC-0600）。

/// 给定已占用根数量 `occupied_count`，返回最多需要探测的候选根数量（原名 + `1..=occupied_count`）。
#[must_use]
pub const fn standard_root_candidate_count(occupied_count: usize) -> usize {
    occupied_count.saturating_add(1)
}

/// 在 `0..candidate_count` 中按升序选择首个未被占用的候选索引（`occupied_mask` 位图中为 0 的位）。
#[must_use]
pub const fn select_first_free_suffix_in_mask(
    occupied_mask: u64,
    candidate_count: usize,
) -> Option<usize> {
    let limit = if candidate_count > 64 {
        64
    } else {
        candidate_count
    };
    let mut index = 0;
    while index < limit {
        if (occupied_mask & (1_u64 << index)) == 0 {
            return Some(index);
        }
        index += 1;
    }
    None
}
