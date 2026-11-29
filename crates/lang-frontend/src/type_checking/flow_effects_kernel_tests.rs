use super::flow_effects_kernel::{
    boolean_literal_outcomes, can_restore_bypassed_version, logical_and_child_demands,
    logical_and_outcomes, logical_or_child_demands, logical_or_outcomes, negate_outcomes,
    rhs_is_bypassed,
};

#[test]
fn boolean_outcomes_and_demands_respect_short_circuit_laws() {
    let always_true = boolean_literal_outcomes(true);
    let always_false = boolean_literal_outcomes(false);
    let unknown = (true, true);

    assert_eq!(always_true, (true, false));
    assert_eq!(always_false, (false, true));
    assert!(rhs_is_bypassed(always_false, true));
    assert!(!rhs_is_bypassed(always_true, true));
    assert!(rhs_is_bypassed(always_true, false));
    assert!(!rhs_is_bypassed(always_false, false));

    assert_eq!(logical_and_outcomes(always_false, unknown), always_false);
    assert_eq!(logical_or_outcomes(always_true, unknown), always_true);
    assert_eq!(
        negate_outcomes(logical_and_outcomes(always_true, unknown)),
        logical_or_outcomes(always_false, unknown)
    );

    assert_eq!(
        logical_and_child_demands((true, false), false, unknown),
        ((true, false), (false, false))
    );
    assert_eq!(
        logical_or_child_demands((false, true), false, unknown),
        ((false, true), (false, false))
    );
}

#[test]
fn can_restore_bypassed_version_guards_saturation_and_monotonicity() {
    assert!(!can_restore_bypassed_version(None, None));
    assert!(!can_restore_bypassed_version(None, Some(0)));
    assert!(can_restore_bypassed_version(None, Some(1)));
    assert!(can_restore_bypassed_version(Some(2), Some(5)));
    assert!(!can_restore_bypassed_version(Some(5), Some(5)));
    assert!(!can_restore_bypassed_version(Some(6), Some(5)));
    assert!(!can_restore_bypassed_version(None, Some(u64::MAX)));
    assert!(!can_restore_bypassed_version(Some(0), Some(u64::MAX)));
    assert!(can_restore_bypassed_version(
        Some(u64::MAX - 2),
        Some(u64::MAX - 1)
    ));
}
