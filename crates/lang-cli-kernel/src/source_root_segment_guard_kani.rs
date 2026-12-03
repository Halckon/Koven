use crate::source_root_segment_guard::{RootSegmentCheck, classify_root_segment_metadata};

#[kani::proof]
fn verify_cli_root_segment_missing_precedence_exhaustive() {
    let is_symlink: bool = kani::any();
    let is_dir: bool = kani::any();
    assert!(classify_root_segment_metadata(false, is_symlink, is_dir) == RootSegmentCheck::Missing);
}

#[kani::proof]
fn verify_cli_root_segment_symlink_precedes_dir_exhaustive() {
    let is_dir: bool = kani::any();
    assert!(classify_root_segment_metadata(true, true, is_dir) == RootSegmentCheck::Symlink);
}

#[kani::proof]
fn verify_cli_root_segment_ok_iff_exhaustive() {
    let exists: bool = kani::any();
    let is_symlink: bool = kani::any();
    let is_dir: bool = kani::any();
    assert!(
        (classify_root_segment_metadata(exists, is_symlink, is_dir) == RootSegmentCheck::Ok)
            == (exists && !is_symlink && is_dir)
    );
}
