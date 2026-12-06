use crate::named_type_identity::check_named_identity;

#[kani::proof]
fn verify_codegen_named_identity_valid_iff_all_hold() {
    let name_len: usize = kani::any();
    let already_seen: bool = kani::any();
    let index_matches: bool = kani::any();
    let report = check_named_identity(name_len, already_seen, index_matches);
    assert_eq!(
        report.is_valid(),
        name_len > 0 && !already_seen && index_matches
    );
}

#[kani::proof]
fn verify_codegen_named_identity_error_count_bounded() {
    let name_len: usize = kani::any();
    let already_seen: bool = kani::any();
    let index_matches: bool = kani::any();
    let report = check_named_identity(name_len, already_seen, index_matches);
    assert!(report.error_count() <= 3);
    assert_eq!(report.error_count() == 0, report.is_valid());
}

#[kani::proof]
fn verify_codegen_named_identity_empty_name_always_invalid() {
    let already_seen: bool = kani::any();
    let index_matches: bool = kani::any();
    let report = check_named_identity(0, already_seen, index_matches);
    assert!(report.empty_name);
    assert!(!report.is_valid());
}
