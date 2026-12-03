//! Kani 有界模型检验 harness：验证 `diagnostic_escape` 的转义分类、长度上下界与单行不变式。

use crate::diagnostic_escape::{
    SourceNameEscape, classify_source_name_char, escaped_source_name_byte_len, severity_label,
};

#[kani::proof]
fn verify_cli_diagnostic_escape_char_partition() {
    let b: u8 = kani::any();
    let ch = b as char;
    match classify_source_name_char(ch) {
        SourceNameEscape::Backslash => assert_eq!(ch, '\\'),
        SourceNameEscape::CarriageReturn => assert_eq!(ch, '\r'),
        SourceNameEscape::LineFeed => assert_eq!(ch, '\n'),
        SourceNameEscape::PassThrough(out) => {
            assert_eq!(out, ch);
            assert_ne!(out, '\\');
            assert_ne!(out, '\r');
            assert_ne!(out, '\n');
        }
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_cli_diagnostic_escape_byte_len_bounds_len_6() {
    let arr: [u8; 6] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= 6);
    let bytes = &arr[..len];

    let escaped_len = escaped_source_name_byte_len(bytes);
    assert!(len <= escaped_len);
    assert!(escaped_len <= 2 * len);

    let mut has_special = false;
    let mut i = 0usize;
    while i < len {
        if matches!(bytes[i], b'\\' | b'\r' | b'\n') {
            has_special = true;
        }
        i += 1;
    }
    assert_eq!(escaped_len == len, !has_special);
}

#[kani::proof]
fn verify_cli_diagnostic_severity_label() {
    assert_eq!(severity_label(true), "error");
    assert_eq!(severity_label(false), "warning");
}
