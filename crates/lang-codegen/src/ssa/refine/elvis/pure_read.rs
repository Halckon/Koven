//! Elvis 右侧可直接求值的纯标量读取与运算。
use super::{super::RefineInputs, fallback::scalar_binary_fallback, position::ungroup_expr};
use lang_frontend::{
    ast::ExpressionId,
    parser::{BinaryOperator, Expression, PrefixOperator},
    type_checking::{
        Copyability, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver, UnitExpressionId,
    },
};

/// 构造实参中的纯标量表达式：标量调用、`if`/`when` 与算术，不移动或改写调用方存储。
pub(super) fn pure_scalar_argument(inputs: &RefineInputs<'_>, expr: ExpressionId) -> bool {
    let expr = ungroup_expr(inputs, expr);
    inputs
        .typed
        .expression_type(UnitExpressionId::new(inputs.source_unit, expr))
        .and_then(|ty| inputs.concrete(ty))
        .is_some_and(|ty| scalar_binary_fallback(inputs, expr, ty))
}

pub(super) fn pure_copyable_read(
    inputs: &RefineInputs<'_>,
    expr: ExpressionId,
    depth: usize,
) -> bool {
    if depth > 16 {
        return false;
    }
    let ast = inputs.parsed.ast();
    let at = |id| UnitExpressionId::new(inputs.source_unit, id);
    let Ok(expr) = crate::ssa::borrow_result_support::ungroup(inputs.parsed, expr, inputs.span)
    else {
        return false;
    };
    // 带符号字面量整体定型，内层数字没有独立的类型事实。
    if super::position::signed_literal(inputs, expr).is_some() {
        return true;
    }
    let Some(ty) = inputs
        .typed
        .expression_type(at(expr))
        .and_then(|ty| inputs.concrete(ty))
    else {
        return false;
    };
    if inputs.typed.copyability(ty) != Copyability::Copyable
        || inputs.typed.expression_falls_through(at(expr)) != Some(true)
    {
        return false;
    }
    match ast.expressions().get(expr).map(|node| node.payload()) {
        Ok(Expression::Literal(_) | Expression::Name) => true,
        Ok(Expression::Member { .. }) => {
            inputs
                .typed
                .aggregate_projection(at(expr))
                .is_some_and(|projection| {
                    projection.kind() == UnitAggregateProjectionKind::Field
                        && inputs.concrete(projection.ty()) == Some(ty)
                        && matches!(
                            projection.receiver(),
                            UnitAggregateProjectionReceiver::Expression(receiver)
                                if receiver.source_unit() == inputs.source_unit
                                    && pure_copyable_read(inputs, receiver.expression(), depth + 1)
                        )
                })
        }
        Ok(Expression::Prefix {
            operator: PrefixOperator::Plus | PrefixOperator::Minus | PrefixOperator::Not,
            operand,
            ..
        }) => pure_copyable_read(inputs, *operand, depth + 1),
        Ok(Expression::Binary {
            left,
            operator:
                BinaryOperator::Add
                | BinaryOperator::Subtract
                | BinaryOperator::Multiply
                | BinaryOperator::Divide
                | BinaryOperator::Remainder
                | BinaryOperator::Shl
                | BinaryOperator::Shr
                | BinaryOperator::Ushr
                | BinaryOperator::BitwiseAnd
                | BinaryOperator::BitwiseXor
                | BinaryOperator::BitwiseOr,
            right,
            ..
        }) => {
            pure_copyable_read(inputs, *left, depth + 1)
                && pure_copyable_read(inputs, *right, depth + 1)
        }
        _ => false,
    }
}
