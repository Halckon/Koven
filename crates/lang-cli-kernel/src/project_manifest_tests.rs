use crate::project_manifest::{
    SourceRootIssue, has_windows_drive_prefix_bytes, valid_project_name_bytes,
    validate_source_root_bytes,
};

#[test]
fn project_name_and_source_root_enforce_manifest_rules() {
    assert!(valid_project_name_bytes(b"demo_app-1"));
    assert!(!valid_project_name_bytes(b""));
    assert!(!valid_project_name_bytes(b"1app"));
    assert!(!valid_project_name_bytes(b"demo/app"));

    assert!(has_windows_drive_prefix_bytes(b"C:"));
    assert!(!has_windows_drive_prefix_bytes(b"1:"));
    assert!(!has_windows_drive_prefix_bytes(b"C"));

    assert_eq!(validate_source_root_bytes(b"src/main"), Ok(()));
    assert_eq!(validate_source_root_bytes(b""), Err(SourceRootIssue::Empty));
    assert_eq!(
        validate_source_root_bytes(b"/src"),
        Err(SourceRootIssue::Absolute)
    );
    assert_eq!(
        validate_source_root_bytes(b"C:/src"),
        Err(SourceRootIssue::Absolute)
    );
    assert_eq!(
        validate_source_root_bytes(b"src\\main"),
        Err(SourceRootIssue::Backslash)
    );
    assert_eq!(
        validate_source_root_bytes(b"src/"),
        Err(SourceRootIssue::TrailingSeparator)
    );
    assert_eq!(
        validate_source_root_bytes(b"src//main"),
        Err(SourceRootIssue::EmptySegment)
    );
    assert_eq!(
        validate_source_root_bytes(b"src/./main"),
        Err(SourceRootIssue::CurrentSegment)
    );
    assert_eq!(
        validate_source_root_bytes(b"src/../main"),
        Err(SourceRootIssue::ParentSegment)
    );
    assert_eq!(
        validate_source_root_bytes(b"src/D:sub"),
        Err(SourceRootIssue::WindowsPrefix)
    );
}
