use super::*;

#[test]
fn text_op_contracts_enforce_utf8_bounds_and_view_roles() {
    assert!(string_literal_contract_holds(true, 16, 1024, true, true));
    assert!(!string_literal_contract_holds(true, 1025, 1024, true, true));
    assert!(!string_literal_contract_holds(true, 16, 1024, false, true));
    assert!(string_from_scalar_allowed(
        StringScalarSourceKind::IntWidth32,
        true
    ));
    assert!(!string_from_scalar_allowed(
        StringScalarSourceKind::Other,
        true
    ));
    assert!(!string_view_operand_allowed(
        StringOperandRole::Place,
        true,
        true,
        true
    ));
    assert!(!string_view_operand_allowed(
        StringOperandRole::ExclusiveLoan,
        false,
        false,
        true
    ));
    assert!(string_view_operand_allowed(
        StringOperandRole::ExclusiveLoan,
        true,
        true,
        false
    ));
    assert!(string_view_operand_allowed(
        StringOperandRole::SharedLoan,
        false,
        false,
        true
    ));
    assert!(string_binary_result_allowed(true, true, true, false));
    assert!(string_binary_result_allowed(true, false, false, true));
}

#[test]
fn float_display_requires_string_owner_result() {
    for kind in [
        StringScalarSourceKind::Float32,
        StringScalarSourceKind::Float64,
    ] {
        assert!(string_from_scalar_allowed(kind, true));
        assert!(!string_from_scalar_allowed(kind, false));
    }
}
