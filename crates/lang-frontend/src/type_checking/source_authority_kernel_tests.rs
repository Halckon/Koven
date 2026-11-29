use super::{
    ParameterMode, RcOperationKind, StringOperationKind,
    source_authority_kernel::{
        SourceGrantDecision, decide_source_grant, is_source_authorized, rc_result_mode,
        string_operation_receiver_mode, string_operation_result_mode,
    },
};

#[test]
fn source_grant_decision_and_membership_enforce_idempotence() {
    let empty: [u32; 0] = [];
    assert!(!is_source_authorized(&empty, &7));
    assert_eq!(
        decide_source_grant(false),
        SourceGrantDecision {
            should_insert: true,
            should_advance_snapshot: true,
        }
    );
    assert_eq!(
        decide_source_grant(true),
        SourceGrantDecision {
            should_insert: false,
            should_advance_snapshot: false,
        }
    );

    let authorized = [3u32, 7u32, 11u32];
    assert!(is_source_authorized(&authorized, &3));
    assert!(is_source_authorized(&authorized, &7));
    assert!(is_source_authorized(&authorized, &11));
    assert!(!is_source_authorized(&authorized, &9));
}

#[test]
fn rc_and_string_operation_modes_match_ownership_contracts() {
    assert_eq!(rc_result_mode(RcOperationKind::Share), ParameterMode::Value);
    assert_eq!(
        rc_result_mode(RcOperationKind::Value),
        ParameterMode::Borrow
    );
    assert_eq!(
        string_operation_receiver_mode(StringOperationKind::Clone),
        ParameterMode::Borrow
    );
    assert_eq!(
        string_operation_result_mode(StringOperationKind::Clone),
        ParameterMode::Value
    );
}
