use super::final_admission_kernel::{
    OwnershipEntryIdentity, classify_ownership_entry_identity_by, complete_file_identity_valid_by,
    has_blocking_error_by,
};

#[test]
fn identity_gates_short_circuit_and_enforce_precedence() {
    assert!(!complete_file_identity_valid_by(
        || false,
        || panic!("same_source must not run"),
        || panic!("compatible_names must not run"),
        || panic!("same_env must not run"),
    ));
    assert!(complete_file_identity_valid_by(
        || true,
        || true,
        || true,
        || true
    ));

    assert_eq!(
        classify_ownership_entry_identity_by(false, false, || {
            panic!("compatible_with_names must not run when name source mismatches")
        }),
        OwnershipEntryIdentity::MismatchedNameSource
    );
    assert_eq!(
        classify_ownership_entry_identity_by(true, false, || {
            panic!("compatible_with_names must not run when typed source mismatches")
        }),
        OwnershipEntryIdentity::MismatchedTypedSource
    );
    assert_eq!(
        classify_ownership_entry_identity_by(true, true, || false),
        OwnershipEntryIdentity::MismatchedAnalysisIdentity
    );
    assert_eq!(
        classify_ownership_entry_identity_by(true, true, || true),
        OwnershipEntryIdentity::Valid
    );
}

#[test]
fn blocking_error_scan_short_circuits_on_first_error() {
    let items = [false, true, false, true];
    let mut visited = 0;
    assert!(has_blocking_error_by(&items, |&b| {
        visited += 1;
        b
    }));
    assert_eq!(visited, 2);

    let clean = [false, false, false];
    let mut clean_visited = 0;
    assert!(!has_blocking_error_by(&clean, |&b| {
        clean_visited += 1;
        b
    }));
    assert_eq!(clean_visited, 3);
}
