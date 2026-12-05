use crate::project_ko_output_guard::{is_ko_extension_bytes, ko_output_enters_source_discovery};

#[test]
fn ko_output_discovery_guard() {
    assert!(is_ko_extension_bytes(b"ko"));
    assert!(!is_ko_extension_bytes(b"o"));
    assert!(!is_ko_extension_bytes(b""));
    assert!(ko_output_enters_source_discovery(true, true));
    assert!(!ko_output_enters_source_discovery(true, false));
    assert!(!ko_output_enters_source_discovery(false, true));
    assert!(!ko_output_enters_source_discovery(false, false));
}
