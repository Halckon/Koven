use crate::parser::{BinaryOperator, PrefixOperator};

use super::constant_evaluation_kernel::{
    StepEvalOutcome, classify_step_eval_by, logical_binary_short_circuits,
    should_fold_negative_integer_literal,
};

#[test]
fn logical_binary_short_circuit_and_neg_int_fold_rules() {
    assert!(logical_binary_short_circuits(
        Some(false),
        BinaryOperator::LogicalAnd
    ));
    assert!(!logical_binary_short_circuits(
        Some(true),
        BinaryOperator::LogicalAnd
    ));
    assert!(logical_binary_short_circuits(
        Some(true),
        BinaryOperator::LogicalOr
    ));
    assert!(!logical_binary_short_circuits(
        Some(false),
        BinaryOperator::LogicalOr
    ));
    assert!(!logical_binary_short_circuits(
        None,
        BinaryOperator::LogicalAnd
    ));
    assert!(!logical_binary_short_circuits(
        Some(false),
        BinaryOperator::Add
    ));

    assert!(should_fold_negative_integer_literal(
        PrefixOperator::Minus,
        true
    ));
    assert!(!should_fold_negative_integer_literal(
        PrefixOperator::Minus,
        false
    ));
    assert!(!should_fold_negative_integer_literal(
        PrefixOperator::Plus,
        true
    ));
    assert!(!should_fold_negative_integer_literal(
        PrefixOperator::Not,
        true
    ));
}

#[test]
fn classify_step_eval_short_circuits_missing_operand() {
    let missing: StepEvalOutcome<u8> = classify_step_eval_by::<u8, u8>(None, |_| {
        panic!("eval must not run when operand is missing");
    });
    assert_eq!(missing, StepEvalOutcome::MissingOperand);
    assert_eq!(
        classify_step_eval_by(Some(3u8), |x| Some(x + 1)),
        StepEvalOutcome::Value(4)
    );
    assert_eq!(
        classify_step_eval_by::<u8, u8>(Some(3u8), |_| None),
        StepEvalOutcome::Failed
    );
}
