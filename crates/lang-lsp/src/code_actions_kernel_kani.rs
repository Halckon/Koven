//! Kani 有界模型检验 harness：验证 `code_actions_kernel` 的区间重叠对称性/自反性与字节扫描边界。

use super::code_actions_kernel::{
    HeaderInsertMode, header_insertion_offset, ranges_overlap_coords, unused_import_delete_end,
};

#[kani::proof]
fn verify_lsp_code_actions_ranges_overlap_sym_and_refl() {
    let a0: (u32, u32) = (kani::any(), kani::any());
    let a1: (u32, u32) = (kani::any(), kani::any());
    let b0: (u32, u32) = (kani::any(), kani::any());
    let b1: (u32, u32) = (kani::any(), kani::any());

    // Symmetry for all coordinate pairs
    assert_eq!(
        ranges_overlap_coords(a0, a1, b0, b1),
        ranges_overlap_coords(b0, b1, a0, a1)
    );
    // Reflexivity for any valid range a0 <= a1
    if a0 <= a1 {
        assert!(ranges_overlap_coords(a0, a1, a0, a1));
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_lsp_code_actions_header_insertion_len_6() {
    let arr: [u8; 6] = kani::any();
    let len: usize = kani::any();
    let header_end: usize = kani::any();
    kani::assume(len <= 6);
    let bytes = &arr[..len];

    let clamped = if header_end <= len { header_end } else { len };
    let (offset, mode) = header_insertion_offset(bytes, header_end);
    assert!(clamped <= offset);
    assert!(offset <= len);
    if mode == HeaderInsertMode::AtEof {
        assert_eq!(offset, len);
    }
    if mode == HeaderInsertMode::SameLineTrailing {
        assert!(offset < len);
        let b = bytes[offset];
        assert!(b != b' ' && b != b'\t' && b != b'\r' && b != b'\n');
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_lsp_code_actions_unused_import_delete_end_len_6() {
    let arr: [u8; 6] = kani::any();
    let len: usize = kani::any();
    let import_end: usize = kani::any();
    kani::assume(len <= 6);
    let bytes = &arr[..len];

    let clamped = if import_end <= len { import_end } else { len };
    let end = unused_import_delete_end(bytes, import_end);
    assert!(clamped <= end);
    assert!(end <= len);
}
