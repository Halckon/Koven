use crate::project_ko_output_guard::{is_ko_extension_bytes, ko_output_enters_source_discovery};

#[kani::proof]
fn verify_cli_ko_output_discovery_iff_exhaustive() {
    let is_ko: bool = kani::any();
    let inside_root: bool = kani::any();
    assert!(ko_output_enters_source_discovery(is_ko, inside_root) == (is_ko && inside_root));
}

#[kani::proof]
fn verify_cli_non_ko_never_enters_discovery_exhaustive() {
    let inside_root: bool = kani::any();
    assert!(!ko_output_enters_source_discovery(false, inside_root));
}

#[kani::proof]
#[kani::unwind(6)]
fn verify_cli_ko_extension_bytes_exact() {
    let b0: u8 = kani::any();
    let b1: u8 = kani::any();
    assert!(is_ko_extension_bytes(&[b0, b1]) == (b0 == b'k' && b1 == b'o'));
    assert!(!is_ko_extension_bytes(b""));
    assert!(!is_ko_extension_bytes(b"k"));
    assert!(!is_ko_extension_bytes(b"ko1"));
}
