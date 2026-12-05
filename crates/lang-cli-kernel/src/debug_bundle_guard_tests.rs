use crate::debug_bundle_guard::{
    DSYM_SUFFIX_LEN, debug_bundle_path_len, is_valid_bundle_dir, is_valid_bundle_file,
};

#[test]
fn bundle_entries_and_suffix_len() {
    assert_eq!(DSYM_SUFFIX_LEN, 5);
    assert!(is_valid_bundle_dir(true, true));
    assert!(!is_valid_bundle_dir(false, true));
    assert!(!is_valid_bundle_dir(true, false));

    assert!(is_valid_bundle_file(true, true, 1));
    assert!(!is_valid_bundle_file(true, true, 0));
    assert!(!is_valid_bundle_file(true, false, 16));
    assert!(!is_valid_bundle_file(false, true, 16));

    assert_eq!(debug_bundle_path_len(7), 12);
}
