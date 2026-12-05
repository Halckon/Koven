use crate::debug_bundle_guard::{
    DSYM_SUFFIX_LEN, debug_bundle_path_len, is_valid_bundle_dir, is_valid_bundle_file,
};

#[kani::proof]
fn verify_cli_debug_bundle_dir_iff_exhaustive() {
    let exists: bool = kani::any();
    let is_dir: bool = kani::any();
    assert!(is_valid_bundle_dir(exists, is_dir) == (exists && is_dir));
}

#[kani::proof]
fn verify_cli_debug_bundle_file_iff_full_u64() {
    let exists: bool = kani::any();
    let is_file: bool = kani::any();
    let len: u64 = kani::any();
    assert!(is_valid_bundle_file(exists, is_file, len) == (exists && is_file && len > 0));
}

#[kani::proof]
fn verify_cli_debug_bundle_path_len_full_usize() {
    let base_len: usize = kani::any();
    let total = debug_bundle_path_len(base_len);
    assert!(total >= base_len);
    if base_len <= usize::MAX - DSYM_SUFFIX_LEN {
        assert!(total == base_len + DSYM_SUFFIX_LEN);
    } else {
        assert!(total == usize::MAX);
    }
}
