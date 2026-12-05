use crate::manifest_header::{
    ManifestHeaderCheck, PROJECT_MANIFEST_SCHEMA, PROJECT_MANIFEST_VERSION,
    validate_manifest_header,
};

#[test]
fn manifest_header_enforces_schema_version_and_roots_precedence() {
    assert_eq!(PROJECT_MANIFEST_SCHEMA, "koven.project");
    assert_eq!(PROJECT_MANIFEST_VERSION, 1);
    assert_eq!(
        validate_manifest_header(false, 2, 0),
        ManifestHeaderCheck::UnsupportedSchema
    );
    assert_eq!(
        validate_manifest_header(true, 2, 0),
        ManifestHeaderCheck::UnsupportedVersion
    );
    assert_eq!(
        validate_manifest_header(true, 1, 0),
        ManifestHeaderCheck::EmptySourceRoots
    );
    assert_eq!(
        validate_manifest_header(true, 1, 2),
        ManifestHeaderCheck::Ok
    );
}
