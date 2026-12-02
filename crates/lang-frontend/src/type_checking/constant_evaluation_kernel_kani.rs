//! Kani 有界模型检验 harness：验证 `constant_evaluation_kernel` 的短路判定、负字面量直通与步骤分流。

use crate::parser::{BinaryOperator, PrefixOperator};

use super::constant_evaluation_kernel::{
    StepEvalOutcome, classify_step_eval_by, logical_binary_short_circuits,
    should_fold_negative_integer_literal,
};

fn any_opt_bool() -> Option<bool> {
    match kani::any::<u8>() % 3 {
        0 => None,
        1 => Some(false),
        _ => Some(true),
    }
}

fn any_binary_operator() -> BinaryOperator {
    match kani::any::<u8>() % 26 {
        0 => BinaryOperator::Multiply,
        1 => BinaryOperator::Divide,
        2 => BinaryOperator::Remainder,
        3 => BinaryOperator::Add,
        4 => BinaryOperator::Subtract,
        5 => BinaryOperator::Shl,
        6 => BinaryOperator::Shr,
        7 => BinaryOperator::Ushr,
        8 => BinaryOperator::BitwiseAnd,
        9 => BinaryOperator::BitwiseXor,
        10 => BinaryOperator::BitwiseOr,
        11 => BinaryOperator::InclusiveRange,
        12 => BinaryOperator::ExclusiveRange,
        13 => BinaryOperator::To,
        14 => BinaryOperator::Elvis,
        15 => BinaryOperator::In,
        16 => BinaryOperator::NotIn,
        17 => BinaryOperator::Less,
        18 => BinaryOperator::Greater,
        19 => BinaryOperator::LessEqual,
        20 => BinaryOperator::GreaterEqual,
        21 => BinaryOperator::Equal,
        22 => BinaryOperator::NotEqual,
        23 => BinaryOperator::LogicalAnd,
        24 => BinaryOperator::LogicalOr,
        _ => BinaryOperator::Add,
    }
}

fn any_prefix_operator() -> PrefixOperator {
    match kani::any::<u8>() % 3 {
        0 => PrefixOperator::Not,
        1 => PrefixOperator::Plus,
        _ => PrefixOperator::Minus,
    }
}

#[kani::proof]
fn verify_logical_binary_short_circuits_exhaustive() {
    let left_bool = any_opt_bool();
    let op = any_binary_operator();
    let res = logical_binary_short_circuits(left_bool, op);

    let expected = (left_bool == Some(false) && op == BinaryOperator::LogicalAnd)
        || (left_bool == Some(true) && op == BinaryOperator::LogicalOr);
    assert_eq!(res, expected);
}

#[kani::proof]
fn verify_should_fold_negative_integer_literal_exhaustive() {
    let op = any_prefix_operator();
    let is_int: bool = kani::any();
    assert_eq!(
        should_fold_negative_integer_literal(op, is_int),
        op == PrefixOperator::Minus && is_int
    );
}

#[kani::proof]
fn verify_classify_step_eval_short_circuit_exhaustive() {
    let has_op: bool = kani::any();
    let input: u8 = kani::any();
    let eval_ok: bool = kani::any();
    let out_val: u8 = kani::any();
    let mut called = false;

    let res = classify_step_eval_by(if has_op { Some(input) } else { None }, |x| {
        called = true;
        assert_eq!(x, input);
        if eval_ok { Some(out_val) } else { None }
    });

    assert_eq!(called, has_op);
    if !has_op {
        assert_eq!(res, StepEvalOutcome::MissingOperand);
    } else if eval_ok {
        assert_eq!(res, StepEvalOutcome::Value(out_val));
    } else {
        assert_eq!(res, StepEvalOutcome::Failed);
    }
}
