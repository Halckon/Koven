use super::*;

#[test]
fn provider_lease_gate_enforces_priority_and_budget() {
    assert_eq!(
        check_map_lease_access(false, true, false, false, false),
        MapLeaseStatus::SourceLoanInactive
    );
    assert_eq!(
        check_map_lease_access(true, false, false, false, false),
        MapLeaseStatus::Ok
    );
    assert_eq!(
        check_map_lease_access(true, true, false, true, true),
        MapLeaseStatus::MissingCursor
    );
    assert_eq!(
        check_map_lease_access(true, true, true, true, false),
        MapLeaseStatus::CursorLeaseMismatch
    );
    assert_eq!(
        check_map_lease_access(true, true, true, true, true),
        MapLeaseStatus::Ok
    );
    assert!(!entry_definition_available(false, true, true));
    assert!(entry_definition_available(true, true, true));
    assert_eq!(provider_fixed_point_budget(0), 256);
    assert_eq!(provider_fixed_point_budget(3), 768);
    assert!(budget_exceeded(257, 0));
    assert!(!budget_exceeded(256, 0));
}
