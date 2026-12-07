use super::*;

#[test]
fn scalar_op_contracts_enforce_arity_and_operand_classes() {
    assert!(float_contract_holds(
        FloatOpKind::Negate,
        true,
        true,
        false,
        false
    ));
    assert!(!float_contract_holds(
        FloatOpKind::Negate,
        true,
        true,
        true,
        true
    ));
    assert!(float_contract_holds(
        FloatOpKind::Binary,
        true,
        true,
        true,
        true
    ));
    assert!(!float_contract_holds(
        FloatOpKind::Binary,
        true,
        true,
        true,
        false
    ));
    assert!(comparison_contract_holds(
        ScalarComparisonKind::Equality,
        true,
        true,
        true,
        false
    ));
    assert!(!comparison_contract_holds(
        ScalarComparisonKind::Ordering,
        true,
        true,
        true,
        false
    ));
    assert!(binary_contract_holds(
        BinaryOpKind::Arithmetic,
        true,
        true,
        true,
        false,
        false,
        true
    ));
    assert!(checked_arithmetic_contract_holds(true, true, true, true));
    assert!(!checked_arithmetic_contract_holds(true, true, true, false));
}
