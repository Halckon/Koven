use crate::stderr_newline_join::{appended_stderr_len, needs_trailing_newline_before_append};

#[test]
fn stderr_newline_join_inserts_separator_iff_nonempty_without_newline() {
    assert!(!needs_trailing_newline_before_append(0, false));
    assert!(!needs_trailing_newline_before_append(5, true));
    assert!(needs_trailing_newline_before_append(5, false));
    assert_eq!(appended_stderr_len(0, false, 10), 10);
    assert_eq!(appended_stderr_len(5, true, 10), 15);
    assert_eq!(appended_stderr_len(5, false, 10), 16);
}
