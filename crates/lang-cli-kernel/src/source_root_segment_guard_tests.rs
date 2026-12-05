use crate::source_root_segment_guard::{RootSegmentCheck, classify_root_segment_metadata};

#[test]
fn root_segment_precedence_and_ok_case() {
    assert_eq!(
        classify_root_segment_metadata(false, true, true),
        RootSegmentCheck::Missing
    );
    assert_eq!(
        classify_root_segment_metadata(true, true, true),
        RootSegmentCheck::Symlink
    );
    assert_eq!(
        classify_root_segment_metadata(true, false, false),
        RootSegmentCheck::NotDirectory
    );
    assert_eq!(
        classify_root_segment_metadata(true, false, true),
        RootSegmentCheck::Ok
    );
}
