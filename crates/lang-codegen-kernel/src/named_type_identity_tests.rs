use crate::named_type_identity::{NamedIdentityReport, check_named_identity};

#[test]
fn valid_named_identity() {
    let report = check_named_identity(5, false, true);
    assert_eq!(
        report,
        NamedIdentityReport {
            empty_name: false,
            duplicate_name: false,
            index_mismatch: false,
        }
    );
    assert!(report.is_valid());
    assert_eq!(report.error_count(), 0);
}

#[test]
fn invalid_named_identities() {
    let all_bad = check_named_identity(0, true, false);
    assert!(!all_bad.is_valid());
    assert_eq!(all_bad.error_count(), 3);

    let dup_only = check_named_identity(3, true, true);
    assert!(!dup_only.is_valid());
    assert_eq!(dup_only.error_count(), 1);
}
