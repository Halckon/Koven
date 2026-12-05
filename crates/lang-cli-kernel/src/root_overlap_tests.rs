use crate::root_overlap::{is_logical_ancestor_bytes, roots_logically_overlap_bytes};

#[test]
fn root_overlap_detects_equal_and_ancestor_case_insensitively() {
    assert!(roots_logically_overlap_bytes(b"src", b"SRC"));
    assert!(is_logical_ancestor_bytes(b"src", b"SRC/sub"));
    assert!(roots_logically_overlap_bytes(b"src", b"SRC/sub"));
    assert!(roots_logically_overlap_bytes(b"SRC/sub", b"src"));
    assert!(!is_logical_ancestor_bytes(b"src", b"src2"));
    assert!(!roots_logically_overlap_bytes(b"src", b"src2"));
}
