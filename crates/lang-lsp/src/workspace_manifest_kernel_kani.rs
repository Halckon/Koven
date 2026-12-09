//! Kani 有界模型检验 harness：验证 `workspace_manifest_kernel` 的十六进制解码、TOML 注释裁剪与 URI 字节分类。

use super::workspace_manifest_kernel::{hex_val, is_uri_unreserved_byte, strip_toml_comment_len};

#[kani::proof]
fn verify_lsp_manifest_hex_val_full_u8() {
    let b: u8 = kani::any();
    let val = hex_val(b);
    if let Some(v) = val {
        assert!(v < 16);
    }
    if b.is_ascii_digit() {
        assert_eq!(val, Some(b - b'0'));
    } else if (b'a'..=b'f').contains(&b) {
        assert_eq!(val, Some(b - b'a' + 10));
        assert_eq!(hex_val(b - 32), val);
    } else if (b'A'..=b'F').contains(&b) {
        assert_eq!(val, Some(b - b'A' + 10));
    } else {
        assert_eq!(val, None);
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_lsp_manifest_strip_toml_comment_len_6() {
    let arr: [u8; 6] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= 6);
    let bytes = &arr[..len];

    let cut = strip_toml_comment_len(bytes);
    assert!(cut <= len);
    if cut < len {
        assert_eq!(bytes[cut], b'#');
    }
    // Leading `#` always cuts at 0.
    if len > 0 && bytes[0] == b'#' {
        assert_eq!(cut, 0);
    }
    // Double-quoted `#` at index 1 (`"#...`) never cuts at index 1.
    if len >= 2 && bytes[0] == b'"' && bytes[1] == b'#' {
        assert!(cut >= 2);
    }
    // Single-quoted `#` at index 1 (`'#...`) never cuts at index 1.
    if len >= 2 && bytes[0] == b'\'' && bytes[1] == b'#' {
        assert!(cut >= 2);
    }
}

#[kani::proof]
fn verify_lsp_manifest_uri_unreserved_byte_full_u8() {
    let b: u8 = kani::any();
    let ok = is_uri_unreserved_byte(b);
    if ok {
        assert!(b < 128);
        assert_ne!(b, b'%');
        assert_ne!(b, b' ');
    }
    if b == b'/' || b == b'-' || b == b'_' || b == b'.' || b == b'~' || b.is_ascii_alphanumeric() {
        assert!(ok);
    }
}
