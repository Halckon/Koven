//! F6 Slice 67 共享纯内核：`lang-lsp/rename` 的偏移平移、编辑区间合法性与切片边界校验。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，严格保持原有早停短路与非重叠门控。

/// 按有序非重叠编辑区间将旧源码偏移平移到重命名后的新偏移。
///
/// 遇到首个 `start > offset` 时立即短路退出；命中包含 `offset` 的区间时落到替换后的新终点。
#[inline]
pub(crate) fn shift_offset(offset: usize, edits: &[(usize, usize)], new_len: usize) -> usize {
    let mut delta: isize = 0;
    for &(start, end) in edits {
        if end <= offset {
            delta += new_len as isize - (end - start) as isize;
        } else if start <= offset {
            return (start as isize + delta).max(0) as usize + new_len;
        } else {
            break;
        }
    }
    (offset as isize + delta).max(0) as usize
}

/// 校验单个有序编辑区间 `[start, end)` 相对于当前游标 `cursor` 与文本长度 `text_len` 非重叠且不越界。
#[inline]
pub(crate) const fn edit_span_valid(
    cursor: usize,
    start: usize,
    end: usize,
    text_len: usize,
) -> bool {
    cursor <= start && start <= end && end <= text_len
}

/// 校验切片区间 `[start, end)` 落在 `[0, text_len]` 内。
#[inline]
pub(crate) const fn span_slice_in_bounds(start: usize, end: usize, text_len: usize) -> bool {
    start <= end && end <= text_len
}
