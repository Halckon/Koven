//! F6 Slice 59 共享纯内核：`type_checking/canonical` 规范化类型表的 intern 槽位规划、后缀截断计数与索引边界门禁。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，无溢出风险。

/// `CanonicalTypeTable::intern` 的纯槽位决策。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InternSlot {
    /// 命中既有结构去重条目，复用原索引且表长不变。
    Existing(usize),
    /// 未命中，在表尾 `current_len` 处追加新条目。
    Append(usize),
}

/// 规划 `intern` 目标槽位：命中 `Some(existing)` 时原样复用，否则分配表尾 `current_len`。
pub(crate) fn plan_intern_slot(existing_index: Option<usize>, current_len: usize) -> InternSlot {
    match existing_index {
        Some(index) => InternSlot::Existing(index),
        None => InternSlot::Append(current_len),
    }
}

/// 校验后缀截断/剥离的 `checkpoint` 边界，并返回 `(retained_len, removed_len)`。
/// 当 `checkpoint > current_len` 时返回 `None`。
pub(crate) fn suffix_split_counts(current_len: usize, checkpoint: usize) -> Option<(usize, usize)> {
    let removed = current_len.checked_sub(checkpoint)?;
    Some((checkpoint, removed))
}

/// 校验类型表索引是否在 `[0, len)` 范围内。
pub(crate) fn valid_entry_index(index: usize, len: usize) -> Option<usize> {
    (index < len).then_some(index)
}
