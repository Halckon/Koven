//! Kani 有界模型检验 harness：验证 `position_adapter_kernel` 的行边界扫描、UTF-16 列步进与范围校验。

use super::position_adapter_kernel::{
    Utf16ColumnStep, change_byte_range_valid, next_line_bounds, u32_position_in_bounds,
    utf16_column_step,
};

#[kani::proof]
#[kani::unwind(8)]
fn verify_lsp_next_line_bounds_len_6() {
    let arr: [u8; 6] = kani::any();
    let len: usize = kani::any();
    let start: usize = kani::any();
    kani::assume(len <= 6);
    kani::assume(start <= len);

    let bytes = &arr[..len];
    let (content_end, next_start) = next_line_bounds(bytes, start);

    // 1. Bounds invariant
    assert!(start <= content_end);
    assert!(content_end <= next_start);
    assert!(next_start <= len);

    // 2. Progress iff not EOF
    assert_eq!(next_start == content_end, content_end == len);

    // 3. Terminator step width <= 2 and exact CRLF / CR / LF classification
    assert!(next_start - content_end <= 2);
    if content_end < len {
        let b = bytes[content_end];
        assert!(b == b'\r' || b == b'\n');
        if b == b'\r' && content_end + 1 < len && bytes[content_end + 1] == b'\n' {
            assert_eq!(next_start, content_end + 2);
        } else {
            assert_eq!(next_start, content_end + 1);
        }
    }
}

#[kani::proof]
fn verify_lsp_utf16_column_step_full_usize() {
    let utf16: usize = kani::any();
    let target_col: usize = kani::any();
    let is_surrogate: bool = kani::any();
    let char_len_utf16 = if is_surrogate { 2usize } else { 1usize };
    kani::assume(utf16 <= target_col);
    kani::assume(utf16 <= usize::MAX - 2);

    let step = utf16_column_step(utf16, char_len_utf16, target_col);
    if utf16 == target_col {
        assert_eq!(step, Utf16ColumnStep::Hit);
    } else if utf16 + char_len_utf16 > target_col {
        assert_eq!(step, Utf16ColumnStep::SplitSurrogate);
        assert!(is_surrogate);
    } else {
        assert_eq!(step, Utf16ColumnStep::Advance(utf16 + char_len_utf16));
    }
}

#[kani::proof]
fn verify_lsp_change_byte_range_and_u32_position_full_usize() {
    let start_byte: usize = kani::any();
    let end_byte: usize = kani::any();
    assert_eq!(
        change_byte_range_valid(start_byte, end_byte),
        start_byte <= end_byte
    );

    let line: usize = kani::any();
    let col: usize = kani::any();
    let res = u32_position_in_bounds(line, col);
    if line <= u32::MAX as usize && col <= u32::MAX as usize {
        assert_eq!(res, Some((line as u32, col as u32)));
    } else {
        assert_eq!(res, None);
    }
}
