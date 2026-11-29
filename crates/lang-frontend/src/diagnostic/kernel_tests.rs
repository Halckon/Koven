use super::kernel::{
    TextValidation, first_duplicate_in_sorted, parse_code_bytes, severity_sort_rank,
    validate_text_bytes,
};
use super::{DiagnosticCodeCatalog, DiagnosticCodeError, Severity, codes};

#[test]
fn parse_code_bytes_and_text_validation_match_contract() {
    assert_eq!(parse_code_bytes(b"L0000"), Some(0));
    assert_eq!(parse_code_bytes(b"L0170"), Some(170));
    assert_eq!(parse_code_bytes(b"L9999"), Some(9999));
    assert_eq!(parse_code_bytes(b"l0001"), None);
    assert_eq!(parse_code_bytes(b"L001"), None);
    assert_eq!(parse_code_bytes(b"L00001"), None);
    assert_eq!(parse_code_bytes(b"L00a1"), None);

    assert_eq!(validate_text_bytes(b""), TextValidation::Empty);
    assert_eq!(validate_text_bytes(b"a\nb"), TextValidation::Multiline);
    assert_eq!(validate_text_bytes(b"a\rb"), TextValidation::Multiline);
    assert_eq!(validate_text_bytes(b"single line"), TextValidation::Valid);

    assert!(severity_sort_rank(Severity::Error) < severity_sort_rank(Severity::Warning));
}

#[test]
fn first_duplicate_and_production_catalog_invariants_hold() {
    assert_eq!(first_duplicate_in_sorted(&[]), None);
    assert_eq!(first_duplicate_in_sorted(&[1]), None);
    assert_eq!(first_duplicate_in_sorted(&[1, 2, 3]), None);
    assert_eq!(first_duplicate_in_sorted(&[1, 2, 2, 3]), Some(2));
    assert_eq!(first_duplicate_in_sorted(&[5, 5]), Some(5));

    // Production catalog builds cleanly with zero duplicates and resolves all registered codes.
    let catalog = codes::catalog().expect("production diagnostic code catalog must be valid");
    assert_eq!(catalog.len(), codes::ALL.len());
    for raw in codes::ALL {
        assert!(catalog.resolve(raw).is_ok(), "missing code {raw}");
    }
    assert!(matches!(
        DiagnosticCodeCatalog::try_new(&["L0001", "L0002", "L0001"]),
        Err(DiagnosticCodeError::DuplicateCode { .. })
    ));
}
