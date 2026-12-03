use super::code_actions_kernel::{
    HeaderInsertMode, header_insertion_offset, ranges_overlap_coords, unused_import_delete_end,
};

#[test]
fn ranges_overlap_coords_covers_touching_and_disjoint() {
    assert!(ranges_overlap_coords((1, 0), (1, 5), (1, 5), (1, 8)));
    assert!(!ranges_overlap_coords((1, 0), (1, 4), (1, 5), (1, 8)));
    assert!(ranges_overlap_coords((0, 0), (2, 0), (1, 3), (1, 4)));
}

#[test]
fn header_insertion_and_unused_import_end_handle_semicolon_crlf_and_trailing() {
    assert_eq!(
        header_insertion_offset(b"package app;  \r\nfun f() {}", 11),
        (16, HeaderInsertMode::AfterLineBreak)
    );
    assert_eq!(
        header_insertion_offset(b"package app; fun f() {}", 11),
        (13, HeaderInsertMode::SameLineTrailing)
    );
    assert_eq!(
        header_insertion_offset(b"package app  ", 11),
        (13, HeaderInsertMode::AtEof)
    );

    assert_eq!(unused_import_delete_end(b"import a.b  \r\nnext", 10), 14);
    assert_eq!(unused_import_delete_end(b"import a.b\nnext", 10), 11);
    assert_eq!(unused_import_delete_end(b"import a.b", 10), 10);
}
