//! Copyable Elvis right-hand fallbacks: pure Copyable reads, construction and range
//! literals, diverging right sides, checked scalar conversions and Result propagation.
use super::super::RefineInputs;
use lang_frontend::{
    ast::ExpressionId,
    parser::{BinaryOperator, Expression, PrefixOperator},
    type_checking::{
        CallableResultSource, Copyability, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitCallTarget, UnitExpressionId, UnitTypeId,
    },
};

/// N03: Copyable Elvis 右侧允许纯 Copyable 字段投影（如 `b.v`、`h.p`、`h.p.a`）及
/// 值类/枚举构造回退（如 `Point(0, 0)`、`Pair(k + 1, k * 2)`、`Color.Red`），
/// 接收者与实参仅限无副作用的 Copyable 字面量、具名读取、字段投影或纯标量算术。
pub(super) fn copyable_construction_fallback(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
    payload: UnitTypeId,
) -> bool {
    let ast = inputs.parsed.ast();
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    if inputs.typed.copyability(payload) != Copyability::Copyable {
        return false;
    }
    if let Some(projection) = inputs.typed.aggregate_projection(at(source))
        && projection.kind() == UnitAggregateProjectionKind::Field
        && inputs.concrete(projection.ty()) == Some(payload)
        && inputs.typed.expression_falls_through(at(source)) == Some(true)
        && let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver()
        && receiver.source_unit() == inputs.source_unit
    {
        return pure_copyable_read(inputs, receiver.expression(), 0);
    }
    let Some(construction) = inputs.typed.construction(at(source)) else {
        return false;
    };
    if inputs.concrete(construction.result_type()) != Some(payload) {
        return false;
    }
    match ast.expressions().get(source).map(|node| node.payload()) {
        Ok(Expression::Call { arguments, .. }) => arguments
            .iter()
            .all(|arg| arg.mode_marker.is_none() && pure_copyable_read(inputs, arg.value, 0)),
        Ok(Expression::Member { .. }) => true,
        _ => false,
    }
}

pub(super) fn integer_range_literal_fallback(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
    payload: UnitTypeId,
) -> bool {
    use lang_frontend::type_checking::IntegerRangeOperationKind;
    let at = UnitExpressionId::new(inputs.source_unit, source);
    inputs.typed.integer_range_operation(at).is_some_and(|op| {
        matches!(
            op.kind(),
            IntegerRangeOperationKind::Inclusive | IntegerRangeOperationKind::Exclusive
        ) && inputs.concrete(op.result_type()) == Some(payload)
            && op.left().source_unit() == inputs.source_unit
            && op.right().source_unit() == inputs.source_unit
            && inputs.typed.expression_falls_through(op.left()) == Some(true)
            && inputs.typed.expression_falls_through(op.right()) == Some(true)
            && pure_copyable_read(inputs, op.left().expression(), 0)
            && pure_copyable_read(inputs, op.right().expression(), 0)
    })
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

/// N03: 任意 Copyable 可空左侧配发散右侧（`return` / `break` / `continue` / `error(...)`）。
pub(super) fn copyable_diverging_elvis(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
) -> Option<UnitTypeId> {
    if inputs.borrow_return.is_some() || inputs.carrier_return.is_some() {
        return None;
    }
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    if inputs.typed.expression_falls_through(at(left)) != Some(true)
        || inputs.typed.expression_falls_through(at(right)) != Some(false)
        || inputs.typed.expression_falls_through(at(expression)) != Some(true)
    {
        return None;
    }
    let payload = inputs.concrete(inputs.typed.expression_type(at(expression))?)?;
    let wrapper = inputs.concrete(inputs.typed.expression_type(at(left))?)?;
    let types = inputs.typed.types();
    (types.get(wrapper)
        == Some(&lang_frontend::type_checking::UnitTypeKind::Nullable(
            payload,
        ))
        && inputs.typed.copyability(wrapper) == Copyability::Copyable)
        .then_some(payload)
}

/// SPEC-1158: Copyable Elvis 右侧准入接收者（及可选实参）为字面量或名称读取的非空受检标量转换调用。
pub(super) fn checked_scalar_conversion_fallback(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
    payload: UnitTypeId,
) -> bool {
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let ast = inputs.parsed.ast();
    let ungroup =
        |expr| crate::ssa::borrow_result_support::ungroup(inputs.parsed, expr, inputs.span).ok();
    inputs
        .typed
        .integer_operation(at(source))
        .is_some_and(|op| {
            let simple_operand = |operand: UnitExpressionId| {
                operand.source_unit() == inputs.source_unit
                    && inputs.typed.expression_falls_through(operand) == Some(true)
                    && matches!(
                        ungroup(operand.expression())
                            .and_then(|root| ast.expressions().get(root).ok())
                            .map(|node| node.payload()),
                        Some(Expression::Literal(_) | Expression::Name)
                    )
            };
            op.expression() == at(source)
                && !op.kind().has_nullable_result()
                && !op.safe()
                && inputs.concrete(op.result_type()) == Some(payload)
                && simple_operand(op.receiver())
                && op.argument().is_none_or(simple_operand)
        })
}

/// N08/N03: pure scalar-argument Result propagation (`f(...)?`) fallback in Copyable Elvis.
pub(super) fn result_propagation_fallback(
    inputs: &RefineInputs<'_>,
    source: UnitExpressionId,
    payload: UnitTypeId,
) -> bool {
    if inputs.borrow_return.is_some() || inputs.carrier_return.is_some() {
        return false;
    }
    let Some(propagation) = inputs.typed.result_propagation(source) else {
        return false;
    };
    let operand = propagation.operand();
    if operand.source_unit() != inputs.source_unit
        || inputs.concrete(propagation.success_type()) != Some(payload)
        || inputs.concrete(propagation.return_carrier()) != Some(inputs.return_type)
        || inputs.typed.expression_falls_through(operand) != Some(true)
    {
        return false;
    }
    let ast = inputs.parsed.ast();
    let Ok(root) = crate::ssa::borrow_result_support::ungroup(
        inputs.parsed,
        operand.expression(),
        inputs.span,
    ) else {
        return false;
    };
    let root_id = UnitExpressionId::new(inputs.source_unit, root);
    match ast.expressions().get(root).ok().map(|n| n.payload()) {
        Some(Expression::Name | Expression::Literal(_)) => true,
        Some(Expression::Call { .. }) => inputs.typed.call(root_id).is_some_and(|call| {
            matches!(call.target(), UnitCallTarget::Declaration(_))
                && call.receiver().is_none()
                && (call.arguments().is_empty() || super::scalar_call_arguments(inputs, root))
                && call.result_source() == CallableResultSource::Owned
                && inputs.owned.call_may_dispatch(root_id) == Some(true)
        }),
        _ => false,
    }
}
