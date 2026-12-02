//! Kani 有界模型检验 harness：验证 `rename_kernel` 的偏移平移、编辑区间校验与切片边界。

use super::rename_kernel::{edit_span_valid, shift_offset, span_slice_in_bounds};

#[kani::proof]
fn verify_lsp_rename_shift_offset_empty_and_after_short_circuit() {
    let offset: usize = kani::any();
    let new_len: usize = kani::any();
    kani::assume(offset <= 1024);
    kani::assume(new_len <= 1024);

    // Empty edits -> identity
    assert_eq!(shift_offset(offset, &[], new_len), offset);

    // First edit strictly after offset -> immediate break, identity regardless of later edits
    let s1: usize = kani::any();
    let e1: usize = kani::any();
    let s2: usize = kani::any();
    let e2: usize = kani::any();
    kani::assume(offset < s1 && s1 <= e1 && e1 <= 2048);
    kani::assume(s2 <= e2 && e2 <= 2048);
    assert_eq!(shift_offset(offset, &[(s1, e1), (s2, e2)], new_len), offset);
}

#[kani::proof]
#[kani::unwind(5)]
fn verify_lsp_rename_shift_offset_same_length_identity_and_single_edit() {
    let offset: usize = kani::any();
    let s: usize = kani::any();
    let e: usize = kani::any();
    let new_len: usize = kani::any();
    kani::assume(s <= e && e <= 1024);
    kani::assume(offset <= 1024);
    kani::assume(new_len <= 1024);

    let shifted = shift_offset(offset, &[(s, e)], new_len);
    if e <= offset {
        assert_eq!(shifted, offset - (e - s) + new_len);
    } else if s <= offset {
        assert_eq!(shifted, s + new_len);
    } else {
        assert_eq!(shifted, offset);
    }

    // Equal-length replacement outside the edit preserves offset exactly.
    if new_len == e - s && (e <= offset || offset < s) {
        assert_eq!(shifted, offset);
    }
}

#[kani::proof]
fn verify_lsp_rename_edit_and_slice_bounds_full_usize() {
    let cursor: usize = kani::any();
    let start: usize = kani::any();
    let end: usize = kani::any();
    let text_len: usize = kani::any();

    let valid_edit = edit_span_valid(cursor, start, end, text_len);
    assert_eq!(
        valid_edit,
        cursor <= start && start <= end && end <= text_len
    );
    if valid_edit {
        assert!(span_slice_in_bounds(start, end, text_len));
        assert!(span_slice_in_bounds(cursor, start, text_len));
    }

    assert_eq!(
        span_slice_in_bounds(start, end, text_len),
        start <= end && end <= text_len
    );
}
