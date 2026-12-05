use crate::resource_intake_policy::allows_cross_file_resource_intake;

#[test]
fn resource_intake_policy_enforces_cross_file_membership() {
    assert!(allows_cross_file_resource_intake(
        1, false, true, 10, 20, 10, 10, 20
    ));
    assert!(allows_cross_file_resource_intake(
        1, false, true, 10, 20, 20, 20, 10
    ));
    assert!(!allows_cross_file_resource_intake(
        1, false, true, 10, 10, 10, 10, 20
    ));
    assert!(!allows_cross_file_resource_intake(
        2, false, true, 10, 20, 10, 10, 20
    ));
    assert!(!allows_cross_file_resource_intake(
        1, true, true, 10, 20, 10, 10, 20
    ));
    assert!(!allows_cross_file_resource_intake(
        1, false, true, 10, 20, 30, 10, 20
    ));
}
