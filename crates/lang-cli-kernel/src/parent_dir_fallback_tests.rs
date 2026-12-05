use crate::parent_dir_fallback::{
    CURRENT_DIR_DOT, effective_dir_bytes, effective_dir_len, should_fallback_to_dot,
};

#[test]
fn empty_falls_back_to_dot_and_nonempty_preserved() {
    assert!(should_fallback_to_dot(0));
    assert!(!should_fallback_to_dot(1));
    assert_eq!(effective_dir_bytes(b""), CURRENT_DIR_DOT);
    assert_eq!(effective_dir_bytes(b"src"), b"src");
    assert_eq!(effective_dir_len(0), 1);
    assert_eq!(effective_dir_len(3), 3);
}
