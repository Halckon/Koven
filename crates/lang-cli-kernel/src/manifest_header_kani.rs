use crate::manifest_header::{
    ManifestHeaderCheck, PROJECT_MANIFEST_SCHEMA, PROJECT_MANIFEST_VERSION,
    validate_manifest_header,
};

#[kani::proof]
fn verify_cli_manifest_header_precedence_full_i64_usize() {
    let schema_ok: bool = kani::any();
    let version: i64 = kani::any();
    let roots: usize = kani::any();
    let check = validate_manifest_header(schema_ok, version, roots);

    if !schema_ok {
        assert_eq!(check, ManifestHeaderCheck::UnsupportedSchema);
    } else if version != 1 {
        assert_eq!(check, ManifestHeaderCheck::UnsupportedVersion);
    } else if roots == 0 {
        assert_eq!(check, ManifestHeaderCheck::EmptySourceRoots);
    } else {
        assert_eq!(check, ManifestHeaderCheck::Ok);
    }
}

#[kani::proof]
fn verify_cli_manifest_header_ok_iff_full_i64_usize() {
    let schema_ok: bool = kani::any();
    let version: i64 = kani::any();
    let roots: usize = kani::any();
    assert_eq!(
        validate_manifest_header(schema_ok, version, roots) == ManifestHeaderCheck::Ok,
        schema_ok && version == 1 && roots > 0
    );
}

#[kani::proof]
fn verify_cli_manifest_header_constants() {
    assert_eq!(PROJECT_MANIFEST_VERSION, 1);
    assert_eq!(PROJECT_MANIFEST_SCHEMA.len(), 13);
}
