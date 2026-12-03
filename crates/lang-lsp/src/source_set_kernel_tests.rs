use super::source_set_kernel::{
    SourceSetMetaError, logical_path_bytes_valid, logical_path_segment_valid,
    validate_source_set_meta,
};

#[test]
fn source_set_meta_enforces_schema_before_version() {
    assert_eq!(
        validate_source_set_meta(false, Some(2)),
        Err(SourceSetMetaError::InvalidSchema)
    );
    assert_eq!(
        validate_source_set_meta(true, Some(2)),
        Err(SourceSetMetaError::InvalidVersion)
    );
    assert_eq!(
        validate_source_set_meta(true, None),
        Err(SourceSetMetaError::InvalidVersion)
    );
    assert_eq!(validate_source_set_meta(true, Some(1)), Ok(()));
}

#[test]
fn logical_path_bytes_valid_covers_valid_and_invalid_shapes() {
    assert!(logical_path_bytes_valid(b"p/main.ko"));
    assert!(logical_path_bytes_valid(b"main.ko"));
    assert!(!logical_path_bytes_valid(b""));
    assert!(!logical_path_bytes_valid(b"/p/main.ko"));
    assert!(!logical_path_bytes_valid(b"p\\main.ko"));
    assert!(!logical_path_bytes_valid(b"p//main.ko"));
    assert!(!logical_path_bytes_valid(b"./main.ko"));
    assert!(!logical_path_bytes_valid(b"../main.ko"));
    assert!(!logical_path_bytes_valid(b"p/main.txt"));

    assert!(!logical_path_segment_valid(b""));
    assert!(!logical_path_segment_valid(b"."));
    assert!(!logical_path_segment_valid(b".."));
    assert!(logical_path_segment_valid(b"..."));
}
