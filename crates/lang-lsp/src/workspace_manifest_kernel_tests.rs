use super::workspace_manifest_kernel::{
    file_uri_path_part, hex_val, is_uri_unreserved_byte, strip_toml_comment_len,
};

#[test]
fn hex_val_and_uri_unreserved_cover_boundaries() {
    assert_eq!(hex_val(b'0'), Some(0));
    assert_eq!(hex_val(b'9'), Some(9));
    assert_eq!(hex_val(b'a'), Some(10));
    assert_eq!(hex_val(b'F'), Some(15));
    assert_eq!(hex_val(b'g'), None);
    assert!(is_uri_unreserved_byte(b'/'));
    assert!(is_uri_unreserved_byte(b'~'));
    assert!(!is_uri_unreserved_byte(b'%'));
    assert!(!is_uri_unreserved_byte(b' '));
}

#[test]
fn strip_toml_comment_len_respects_quotes_and_escapes() {
    assert_eq!(strip_toml_comment_len(b"key = 1 # comment"), 8);
    assert_eq!(strip_toml_comment_len(br##"key = "#not" # real"##), 13);
    assert_eq!(strip_toml_comment_len(br##"key = "\"#still" # end"##), 17);
    assert_eq!(
        strip_toml_comment_len(b"source-roots = ['src#generated'] # trailing"),
        33
    );
    assert_eq!(
        strip_toml_comment_len(br##"key = 'a\' # comment after literal backslash"##),
        11
    );
    assert_eq!(
        strip_toml_comment_len(br##"key = "don't # cut" # real"##),
        20
    );
    assert_eq!(
        strip_toml_comment_len(br##"key = 'say "hi" # ok' # real"##),
        22
    );
    assert_eq!(strip_toml_comment_len(b"plain = true"), 12);

    assert_eq!(file_uri_path_part("file:///tmp/a.ko"), Some("/tmp/a.ko"));
    assert_eq!(
        file_uri_path_part("file://localhost/tmp/a.ko"),
        Some("/tmp/a.ko")
    );
    assert_eq!(file_uri_path_part("file://relative"), None);
    assert_eq!(file_uri_path_part("https://example.com/a"), None);
}
