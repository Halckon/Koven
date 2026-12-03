use crate::diagnostic_escape::{
    SourceNameEscape, classify_source_name_char, escape_source_name, escaped_source_name_byte_len,
    severity_label,
};

#[test]
fn escape_source_name_preserves_single_line_and_exact_len() {
    let raw = "virtual\\name\r\n.ko";
    let escaped = escape_source_name(raw);
    assert_eq!(escaped, "virtual\\\\name\\r\\n.ko");
    assert_eq!(escaped.len(), escaped_source_name_byte_len(raw.as_bytes()));
    assert!(!escaped.contains('\r'));
    assert!(!escaped.contains('\n'));

    assert_eq!(
        classify_source_name_char('a'),
        SourceNameEscape::PassThrough('a')
    );
    assert_eq!(classify_source_name_char('\n'), SourceNameEscape::LineFeed);
    assert_eq!(severity_label(true), "error");
    assert_eq!(severity_label(false), "warning");
}
