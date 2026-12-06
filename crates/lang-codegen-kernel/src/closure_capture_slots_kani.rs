use crate::closure_capture_slots::{
    ClosureEnvStatus, check_closure_capture_header, is_closure_slot_aligned,
};

#[kani::proof]
fn verify_codegen_closure_header_valid_iff_eq() {
    let capture_count: usize = kani::any();
    let has_env: bool = kani::any();
    let field_count: usize = kani::any();
    let env = if has_env { Some(field_count) } else { None };
    let report = check_closure_capture_header(capture_count, env);
    assert_eq!(report.empty_captures, capture_count == 0);
    assert_eq!(
        report.env_status == ClosureEnvStatus::Valid,
        has_env && field_count == capture_count
    );
}

#[kani::proof]
fn verify_codegen_closure_header_missing_env() {
    let capture_count: usize = kani::any();
    let report = check_closure_capture_header(capture_count, None);
    assert_eq!(report.env_status, ClosureEnvStatus::MissingEnvironment);
}

#[kani::proof]
fn verify_codegen_closure_slot_aligned_iff() {
    let matches_field: bool = kani::any();
    assert_eq!(is_closure_slot_aligned(matches_field), matches_field);
}
