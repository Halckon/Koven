use super::*;

#[test]
fn nested_carrier_gates_enforce_clean_invoke_and_three_outcomes() {
    assert!(is_nested_carrier_signature(2, true, true, 5));
    assert!(!is_nested_carrier_signature(2, true, true, 4));
    assert!(is_nested_invoke_clean(
        false,
        false,
        false,
        false,
        false,
        false,
        NestedSelection::Thin,
        true
    ));
    assert!(!is_nested_invoke_clean(
        false,
        false,
        false,
        false,
        false,
        false,
        NestedSelection::Local,
        true
    ));
    assert!(is_nested_early_drop_allowed(
        true, false, true, false, false, false, false
    ));
    assert!(!is_nested_early_drop_allowed(
        true, true, false, true, false, true, false
    ));
    assert!(is_nested_verify_complete(6, 6, 2, true, true, true));
    assert!(!is_nested_verify_complete(6, 6, 2, true, true, false));
}
