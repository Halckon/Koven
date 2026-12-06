use crate::resource_intake_policy::allows_cross_file_resource_intake;

#[kani::proof]
fn verify_cli_resource_intake_requires_single_caller_and_distinct_owner_body() {
    let callers: usize = kani::any();
    let add_col: bool = kani::any();
    let nom: bool = kani::any();
    let owner: u32 = kani::any();
    let body: u32 = kani::any();
    let callee: u32 = kani::any();
    let pa: u32 = kani::any();
    let pb: u32 = kani::any();

    let ok = allows_cross_file_resource_intake(callers, add_col, nom, owner, body, callee, pa, pb);
    if ok {
        assert_eq!(callers, 1);
        assert!(!add_col);
        assert!(nom);
        assert_ne!(owner, body);
    }
}

#[kani::proof]
fn verify_cli_resource_intake_pair_symmetric_full_u32() {
    let callers: usize = kani::any();
    let add_col: bool = kani::any();
    let nom: bool = kani::any();
    let owner: u32 = kani::any();
    let body: u32 = kani::any();
    let callee: u32 = kani::any();
    let pa: u32 = kani::any();
    let pb: u32 = kani::any();

    assert_eq!(
        allows_cross_file_resource_intake(callers, add_col, nom, owner, body, callee, pa, pb),
        allows_cross_file_resource_intake(callers, add_col, nom, owner, body, callee, pb, pa)
    );
}

#[kani::proof]
fn verify_cli_resource_intake_rejects_extra_column_and_non_nominal() {
    let owner: u32 = kani::any();
    let body: u32 = kani::any();
    let callee: u32 = kani::any();
    let pa: u32 = kani::any();
    let pb: u32 = kani::any();
    assert!(!allows_cross_file_resource_intake(
        1, true, true, owner, body, callee, pa, pb
    ));
    assert!(!allows_cross_file_resource_intake(
        1, false, false, owner, body, callee, pa, pb
    ));
}
