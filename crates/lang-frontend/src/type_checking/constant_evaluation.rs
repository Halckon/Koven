//! Shared iterative evaluator; adapters supply source identity, typed literals and selected values.
use super::constant_value::{ConstValue as Value, decode_char_literal, decode_text};
use crate::{
    ast::ExpressionId,
    parser::{
        BinaryOperator, Expression, FloatLiteralKind, IntegerLiteralKind, LiteralKind,
        PrefixOperator, StringPart,
    },
    source::Span,
};

/// The adapter preserves source identity when entering a local AST child. Name selection,
/// dependency ordering and cycle rejection must be complete before evaluation starts.
pub(super) trait ConstantEvaluationContext {
    type Id: Copy;
    type Error;
    fn node(&self, expression: Self::Id) -> Result<(Expression, Span), Self::Error>;
    fn child(&self, parent: Self::Id, local: ExpressionId) -> Self::Id;
    fn text(&self, span: Span) -> Result<&str, Self::Error>;
    fn reference_value(&self, expression: Self::Id) -> Option<Value>;
    fn integer_value(
        &self,
        expression: Self::Id,
        span: Span,
        kind: IntegerLiteralKind,
        negative: bool,
    ) -> Result<Option<Value>, Self::Error>;
    fn evaluation_failure(&mut self, span: Span) -> Result<Option<Value>, Self::Error>;
}

enum Step<Id> {
    Enter(Id),
    Prefix(PrefixOperator, Span),
    Left(BinaryOperator, Id, Span),
    Binary(BinaryOperator, Value, Span),
}

/// 浮点字面量按其后缀定型并取 IEEE 754 位模式；类型检查已拒绝非有限值。
fn float_value(text: &str, kind: FloatLiteralKind) -> Option<Value> {
    let digits = super::float_literal_core(text, kind)?;
    match kind {
        FloatLiteralKind::Float => digits
            .parse::<f32>()
            .ok()
            .filter(|value| value.is_finite())
            .map(|value| Value::Float(value.to_bits())),
        FloatLiteralKind::Double => digits
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .map(|value| Value::Double(value.to_bits())),
    }
}

pub(super) fn evaluate<C: ConstantEvaluationContext>(
    context: &mut C,
    root: C::Id,
) -> Result<Option<Value>, C::Error> {
    let mut pending = vec![Step::Enter(root)];
    let mut value = None;
    while let Some(step) = pending.pop() {
        match step {
            Step::Enter(expression) => {
                let (node, span) = context.node(expression)?;
                match node {
                    Expression::Group { expression: child } => {
                        pending.push(Step::Enter(context.child(expression, child)))
                    }
                    Expression::Name | Expression::Member { .. } => {
                        value = context.reference_value(expression);
                    }
                    Expression::Literal(LiteralKind::Boolean(boolean)) => {
                        value = Some(Value::Boolean(boolean))
                    }
                    Expression::Literal(LiteralKind::Integer(kind)) => {
                        value = context.integer_value(expression, span, kind, false)?;
                    }
                    Expression::Literal(LiteralKind::Float(kind)) => {
                        value = float_value(context.text(span)?, kind);
                    }
                    Expression::Literal(LiteralKind::Char) => {
                        value = decode_char_literal(context.text(span)?).map(Value::Char);
                    }
                    Expression::String { parts } => {
                        let mut bytes = Vec::new();
                        for part in parts {
                            let StringPart::Text(span) = part else {
                                return Ok(None);
                            };
                            let raw = context.text(span)?;
                            let Some(length) = super::constant_value::decoded_text_length(raw)
                            else {
                                return Ok(None);
                            };
                            if super::string_length::checked_string_length(
                                bytes.len() as u64,
                                length,
                            )
                            .is_none()
                            {
                                return context.evaluation_failure(span);
                            }
                            let Some(text) = decode_text(raw) else {
                                return Ok(None);
                            };
                            bytes.extend_from_slice(text.as_bytes());
                        }
                        value = Some(Value::String(bytes.into()));
                    }
                    Expression::Prefix {
                        operator,
                        operator_span,
                        operand,
                    } => {
                        let operand = context.child(expression, operand);
                        let (operand_node, operand_span) = context.node(operand)?;
                        // Negative literal magnitude can be one greater than the positive type bound.
                        if super::constant_evaluation_kernel::should_fold_negative_integer_literal(
                            operator,
                            matches!(operand_node, Expression::Literal(LiteralKind::Integer(_))),
                        ) && let Expression::Literal(LiteralKind::Integer(kind)) = &operand_node
                        {
                            value = context.integer_value(expression, operand_span, *kind, true)?;
                        } else {
                            pending.push(Step::Prefix(operator, operator_span));
                            pending.push(Step::Enter(operand));
                        }
                    }
                    Expression::Binary {
                        left,
                        operator,
                        operator_span,
                        right,
                    } => {
                        pending.push(Step::Left(
                            operator,
                            context.child(expression, right),
                            operator_span,
                        ));
                        pending.push(Step::Enter(context.child(expression, left)));
                    }
                    _ => return Ok(None),
                }
            }
            Step::Prefix(operator, span) => {
                match super::constant_evaluation_kernel::classify_step_eval_by(
                    value.take(),
                    |operand| operand.prefix(operator),
                ) {
                    super::constant_evaluation_kernel::StepEvalOutcome::MissingOperand => {
                        return Ok(None);
                    }
                    super::constant_evaluation_kernel::StepEvalOutcome::Failed => {
                        return context.evaluation_failure(span);
                    }
                    super::constant_evaluation_kernel::StepEvalOutcome::Value(next) => {
                        value = Some(next);
                    }
                }
            }
            Step::Left(operator, right, span) => {
                let Some(left) = value.take() else {
                    return Ok(None);
                };
                let left_bool = match left {
                    Value::Boolean(boolean) => Some(boolean),
                    _ => None,
                };
                if super::constant_evaluation_kernel::logical_binary_short_circuits(
                    left_bool, operator,
                ) {
                    value = Some(left);
                } else {
                    pending.push(Step::Binary(operator, left, span));
                    pending.push(Step::Enter(right));
                }
            }
            Step::Binary(operator, left, span) => {
                match super::constant_evaluation_kernel::classify_step_eval_by(
                    value.take(),
                    |right| left.binary(operator, right),
                ) {
                    super::constant_evaluation_kernel::StepEvalOutcome::MissingOperand => {
                        return Ok(None);
                    }
                    super::constant_evaluation_kernel::StepEvalOutcome::Failed => {
                        return context.evaluation_failure(span);
                    }
                    super::constant_evaluation_kernel::StepEvalOutcome::Value(next) => {
                        value = Some(next);
                    }
                }
            }
        }
    }
    Ok(value)
}
