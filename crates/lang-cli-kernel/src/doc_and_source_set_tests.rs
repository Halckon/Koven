use crate::doc_and_source_set::{
    DocArgsKind, SourceSetArgsKind, classify_doc_args, classify_source_set_args,
    is_absolute_posix_file_uri_path, logical_path_has_no_backslash,
};

#[test]
fn doc_and_source_set_classification_and_guards() {
    assert_eq!(classify_doc_args(1, false), DocArgsKind::SourcePath);
    assert_eq!(classify_doc_args(1, true), DocArgsKind::UnknownOption);
    assert_eq!(classify_doc_args(0, false), DocArgsKind::ExpectedOnePath);
    assert_eq!(classify_doc_args(2, false), DocArgsKind::ExpectedOnePath);

    assert_eq!(
        classify_source_set_args(2, true, false),
        SourceSetArgsKind::ProjectManifest
    );
    assert_eq!(
        classify_source_set_args(2, true, true),
        SourceSetArgsKind::InvalidUsage
    );
    assert_eq!(
        classify_source_set_args(2, false, false),
        SourceSetArgsKind::InvalidUsage
    );
    assert_eq!(
        classify_source_set_args(1, true, false),
        SourceSetArgsKind::InvalidUsage
    );

    assert!(logical_path_has_no_backslash(b"src/main.ko"));
    assert!(!logical_path_has_no_backslash(b"src\\main.ko"));
    assert!(is_absolute_posix_file_uri_path(b"/tmp/main.ko"));
    assert!(!is_absolute_posix_file_uri_path(b"C:/tmp/main.ko"));
    assert!(!is_absolute_posix_file_uri_path(b""));
}
