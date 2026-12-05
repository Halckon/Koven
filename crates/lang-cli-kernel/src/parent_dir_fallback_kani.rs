use crate::parent_dir_fallback::{
    CURRENT_DIR_DOT, effective_dir_bytes, effective_dir_len, should_fallback_to_dot,
};

#[kani::proof]
fn verify_cli_parent_dir_len_always_positive_full_usize() {
    let raw_len: usize = kani::any();
    let eff = effective_dir_len(raw_len);
    assert!(eff >= 1);
    assert!(should_fallback_to_dot(raw_len) == (raw_len == 0));
    if raw_len == 0 {
        assert!(eff == 1);
    } else {
        assert!(eff == raw_len);
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_cli_parent_dir_empty_slice_returns_dot() {
    assert!(effective_dir_bytes(b"") == CURRENT_DIR_DOT);
    assert!(effective_dir_bytes(b".") == b".");
}

#[kani::proof]
fn verify_cli_parent_dir_idempotent_len_full_usize() {
    let raw_len: usize = kani::any();
    assert!(effective_dir_len(effective_dir_len(raw_len)) == effective_dir_len(raw_len));
}
