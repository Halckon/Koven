//! F6 Slice 65 共享纯内核：`lang-lsp/position_adapter` 的行边界扫描、UTF-16 列步进与变更范围校验。
//!
//! 生产代码与 Kani harness 直接共享本模块的纯函数；零堆分配，严格保持原有控制流与短路边界。

/// UTF-16 列步进决策：精确命中目标列、落入代理对中间或继续前进。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Utf16ColumnStep {
    /// 当前字符起点正好等于目标 UTF-16 列。
    Hit,
    /// 当前字符（代理对）跨过了目标 UTF-16 列，目标落在代理对中间。
    SplitSurrogate,
    /// 当前字符结束后仍未超过目标列，返回推进后的 UTF-16 列。
    Advance(usize),
}

/// 校验 `(line, column)` 是否落在 LSP `u32` 范围内并完成无损窄化。
#[inline]
pub(crate) const fn u32_position_in_bounds(line: usize, column: usize) -> Option<(u32, u32)> {
    if line <= u32::MAX as usize && column <= u32::MAX as usize {
        Some((line as u32, column as u32))
    } else {
        None
    }
}

/// 校验增量文本变更的字节范围是否满足 `start_byte <= end_byte`。
#[inline]
pub(crate) const fn change_byte_range_valid(start_byte: usize, end_byte: usize) -> bool {
    start_byte <= end_byte
}

/// 从 `start` 起扫描当前行内容终点与下一行起点，支持 LF、CRLF 与孤立 CR。
#[inline]
pub(crate) fn next_line_bounds(bytes: &[u8], start: usize) -> (usize, usize) {
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'\r' => {
                let next = if bytes.get(i + 1) == Some(&b'\n') {
                    i + 2
                } else {
                    i + 1
                };
                return (i, next);
            }
            b'\n' => return (i, i + 1),
            _ => i += 1,
        }
    }
    (bytes.len(), bytes.len())
}

/// 单步推进 UTF-16 列计数，判定命中、代理对分裂或继续扫描。
#[inline]
pub(crate) const fn utf16_column_step(
    utf16: usize,
    char_len_utf16: usize,
    target_col: usize,
) -> Utf16ColumnStep {
    if utf16 == target_col {
        Utf16ColumnStep::Hit
    } else {
        let next = utf16.saturating_add(char_len_utf16);
        if next > target_col {
            Utf16ColumnStep::SplitSurrogate
        } else {
            Utf16ColumnStep::Advance(next)
        }
    }
}
