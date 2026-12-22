//! Pure fallback expression validators for Copyable Elvis joins.
use super::super::RefineInputs;
use super::position::signed_literal;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    parser::{Expression, LiteralKind, PrefixOperator, Statement, StringPart},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, NominalKind,
        UnitAggregateProjectionKind, UnitAggregateProjectionReceiver, UnitCallTarget,
        UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

/// N03: Copyable Elvis 右侧允许纯 Copyable 值类/枚举构造回退（如 `Point(0, 0)`、`Color.Red`），
/// 实参仅限无副作用的 Copyable 字面量或具名读取。
pub(super) fn copyable_construction_fallback(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
    payload: UnitTypeId,
) -> bool {
    let ast = inputs.parsed.ast();
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let Some(construction) = inputs.typed.construction(at(source)) else {
        return false;
    };
    if inputs.concrete(construction.result_type()) != Some(payload)
        || inputs.typed.copyability(payload) != Copyability::Copyable
    {
        return false;
    }
    let simple_copyable = |expr: ExpressionId| {
        let Ok(root) =
            crate::ssa::borrow_result_support::ungroup(inputs.parsed, expr, inputs.span)
        else {
            return false;
        };
        if inputs.typed.expression_falls_through(at(root)) != Some(true) {
            return false;
        }
        let Some(ty) = inputs
            .typed
            .expression_type(at(root))
            .and_then(|ty| inputs.concrete(ty))
        else {
            return false;
        };
        if inputs.typed.copyability(ty) != Copyability::Copyable {
            return false;
        }
        match ast.expressions().get(root).map(|node| node.payload()) {
            Ok(Expression::Literal(_) | Expression::Name) => true,
            Ok(Expression::Prefix { .. }) => {
                matches!(
                    signed_literal(inputs, root),
                    Some(LiteralKind::Integer(_) | LiteralKind::Float(_))
                ) || boolean_not_fallback(inputs, root, ty)
            }
            Ok(Expression::Binary { .. }) => pure_scalar_binary_fallback(inputs, root, ty),
            Ok(Expression::Member { .. }) => copyable_field_projection_fallback(inputs, root, ty),
            Ok(Expression::Call { .. }) => {
                super::copyable_call_temporary(inputs, root, root, ty, false)
            }
            Ok(Expression::If { .. }) => copyable_if_fallback(inputs, root, ty),
            _ => false,
        }
    };
    match ast.expressions().get(source).map(|node| node.payload()) {
        Ok(Expression::Call { arguments, .. }) => arguments
            .iter()
            .all(|arg| arg.mode_marker.is_none() && simple_copyable(arg.value)),
        Ok(Expression::Member { .. }) => true,
        _ => false,
    }
}

/// N03: Copyable Elvis 右侧允许纯字段投影（如 `h.n` 或嵌套 `outer.inner.n`），
/// 接收者须为具名读取或递归纯字段投影，且整个投影会 fall-through。
pub(super) fn copyable_field_projection_fallback(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
    payload: UnitTypeId,
) -> bool {
    let ast = inputs.parsed.ast();
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    if inputs.typed.copyability(payload) != Copyability::Copyable {
        return false;
    }
    let mut current = source;
    let mut is_outer = true;
    for _ in 0..64 {
        let Ok(root) = crate::ssa::borrow_result_support::ungroup(inputs.parsed, current, inputs.span)
        else {
            return false;
        };
        if inputs.typed.expression_falls_through(at(root)) != Some(true) {
            return false;
        }
        let Some(projection) = inputs.typed.aggregate_projection(at(root)) else {
            return !is_outer
                && ast
                    .expressions()
                    .get(root)
                    .is_ok_and(|node| matches!(node.payload(), Expression::Name));
        };
        if projection.kind() != UnitAggregateProjectionKind::Field {
            return false;
        }
        if is_outer && inputs.concrete(projection.ty()) != Some(payload) {
            return false;
        }
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return false;
        };
        if receiver.source_unit() != inputs.source_unit {
            return false;
        }
        current = receiver.expression();
        is_outer = false;
    }
    false
}

/// N03: Copyable `Boolean?` Elvis 右侧允许纯逻辑非前缀（如 `!flag`、`!false`、`!!flag`）。
pub(super) fn boolean_not_fallback(
    inputs: &RefineInputs<'_>,
    mut source: ExpressionId,
    payload: UnitTypeId,
) -> bool {
    use BuiltinType;
    if inputs.typed.types().get(payload) != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean)) {
        return false;
    }
    let ast = inputs.parsed.ast();
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let mut saw_not = false;
    for _ in 0..64 {
        let Ok(root) =
            crate::ssa::borrow_result_support::ungroup(inputs.parsed, source, inputs.span)
        else {
            return false;
        };
        if inputs.typed.expression_falls_through(at(root)) != Some(true)
            || inputs
                .typed
                .expression_type(at(root))
                .and_then(|t| inputs.concrete(t))
                != Some(payload)
        {
            return false;
        }
        match ast.expressions().get(root).ok().map(|n| n.payload()) {
            Some(Expression::Prefix {
                operator: PrefixOperator::Not,
                operand,
                ..
            }) => {
                saw_not = true;
                source = *operand;
            }
            Some(Expression::Literal(LiteralKind::Boolean(_)) | Expression::Name) => {
                return saw_not;
            }
            _ => return false,
        }
    }
    false
}

/// N03: Copyable Elvis 右侧允许纯 Copyable 标量算术/位运算表达式（如 `1 + 2`、`a * 2 + 1`、`x or 1`），
/// 操作数仅限会 fall-through 的 Copyable 标量字面量、具名读取、带符号字面量或递归的纯标量二元运算。
pub(super) fn pure_scalar_binary_fallback(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
    payload: UnitTypeId,
) -> bool {
    use lang_frontend::parser::BinaryOperator;
    use BuiltinType;
    let ast = inputs.parsed.ast();
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let is_scalar = |ty: UnitTypeId| {
        matches!(
            inputs.typed.types().get(ty),
            Some(UnitTypeKind::Builtin(builtin))
                if matches!(builtin, BuiltinType::Boolean | BuiltinType::Char)
                    || crate::ssa::lowering_support::is_integer_builtin(*builtin)
                    || crate::ssa::lowering_support::is_float_builtin(*builtin)
        )
    };
    let is_pure_op = |op: BinaryOperator| {
        matches!(
            op,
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
                | BinaryOperator::BitwiseOr
                | BinaryOperator::Less
                | BinaryOperator::Greater
                | BinaryOperator::LessEqual
                | BinaryOperator::GreaterEqual
                | BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::LogicalAnd
                | BinaryOperator::LogicalOr
        )
    };
    fn is_pure_operand(
        inputs: &RefineInputs<'_>,
        expr: ExpressionId,
        is_scalar: &dyn Fn(UnitTypeId) -> bool,
        is_pure_op: &dyn Fn(BinaryOperator) -> bool,
        depth: usize,
    ) -> bool {
        if depth > 64 {
            return false;
        }
        let ast = inputs.parsed.ast();
        let at = |e| UnitExpressionId::new(inputs.source_unit, e);
        let Ok(root) =
            crate::ssa::borrow_result_support::ungroup(inputs.parsed, expr, inputs.span)
        else {
            return false;
        };
        if inputs.typed.expression_falls_through(at(root)) != Some(true) {
            return false;
        }
        let Some(ty) = inputs
            .typed
            .expression_type(at(root))
            .and_then(|t| inputs.concrete(t))
        else {
            return false;
        };
        if !is_scalar(ty) {
            return false;
        }
        match ast.expressions().get(root).ok().map(|n| n.payload()) {
            Some(Expression::Literal(_) | Expression::Name) => true,
            Some(Expression::Prefix { .. }) => {
                matches!(
                    signed_literal(inputs, root),
                    Some(LiteralKind::Integer(_) | LiteralKind::Float(_))
                ) || boolean_not_fallback(inputs, root, ty)
            }
            Some(Expression::Binary {
                left,
                operator,
                right,
                ..
            }) if is_pure_op(*operator) => {
                (is_pure_operand(inputs, *left, is_scalar, is_pure_op, depth + 1)
                    && is_pure_operand(inputs, *right, is_scalar, is_pure_op, depth + 1))
                    || (matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual)
                        && is_pure_nominal_or_string_eq(inputs, *left, *right, ty))
            }
            Some(Expression::Call { .. }) => {
                super::copyable_call_temporary(inputs, root, root, ty, false)
                    || checked_scalar_conversion_fallback(inputs, root, ty)
            }
            Some(Expression::Member { .. }) => {
                copyable_field_projection_fallback(inputs, root, ty)
            }
            Some(Expression::If { .. }) => copyable_if_fallback(inputs, root, ty),
            _ => false,
        }
    }
    if !is_scalar(payload)
        || inputs.typed.expression_falls_through(at(source)) != Some(true)
        || inputs
            .typed
            .expression_type(at(source))
            .and_then(|t| inputs.concrete(t))
            != Some(payload)
    {
        return false;
    }
    matches!(
        ast.expressions().get(source).ok().map(|n| n.payload()),
        Some(Expression::Binary {
            left,
            operator,
            right,
            ..
        }) if is_pure_op(*operator)
            && ((is_pure_operand(inputs, *left, &is_scalar, &is_pure_op, 0)
                && is_pure_operand(inputs, *right, &is_scalar, &is_pure_op, 0))
                || (matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual)
                    && is_pure_nominal_or_string_eq(inputs, *left, *right, payload)))
    )
}

fn is_pure_nominal_or_string_eq(
    inputs: &RefineInputs<'_>,
    left: ExpressionId,
    right: ExpressionId,
    result_ty: UnitTypeId,
) -> bool {
    if inputs.typed.types().get(result_ty) != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean)) {
        return false;
    }
    let ast = inputs.parsed.ast();
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let operand_ty = |expr: ExpressionId| {
        let root =
            crate::ssa::borrow_result_support::ungroup(inputs.parsed, expr, inputs.span).ok()?;
        if inputs.typed.expression_falls_through(at(root)) != Some(true) {
            return None;
        }
        let ty = inputs.concrete(inputs.typed.expression_type(at(root))?)?;
        let is_string =
            inputs.typed.types().get(ty) == Some(&UnitTypeKind::Builtin(BuiltinType::String));
        let is_nominal = matches!(
            inputs.typed.types().get(ty),
            Some(UnitTypeKind::Nominal { declaration, .. })
                if inputs
                    .typed
                    .signatures()
                    .declaration(*declaration)
                    .and_then(|s| s.nominal())
                    .is_some_and(|n| matches!(n.kind(), NominalKind::EnumClass | NominalKind::ValueClass))
        );
        let node_payload = ast.expressions().get(root).ok()?.payload();
        if is_string {
            let pure_str = matches!(node_payload, Expression::Name)
                || matches!(node_payload, Expression::String { parts }
                    if parts.iter().all(|part| matches!(part, StringPart::Text(_))));
            return pure_str.then_some(ty);
        }
        if !is_nominal || inputs.typed.copyability(ty) != Copyability::Copyable {
            return None;
        }
        let pure = matches!(node_payload, Expression::Name)
            || copyable_construction_fallback(inputs, root, ty)
            || copyable_field_projection_fallback(inputs, root, ty);
        pure.then_some(ty)
    };
    matches!((operand_ty(left), operand_ty(right)), (Some(l), Some(r)) if l == r)
}

/// N03: 标量调用实参允许字面量、具名读取、带符号字面量、逻辑非前缀、纯字段投影与纯标量二元运算。
pub(super) fn pure_scalar_argument(
    inputs: &RefineInputs<'_>,
    expr: ExpressionId,
    ty: UnitTypeId,
) -> bool {
    let ast = inputs.parsed.ast();
    let Ok(root) = crate::ssa::borrow_result_support::ungroup(inputs.parsed, expr, inputs.span)
    else {
        return false;
    };
    match ast.expressions().get(root).ok().map(|n| n.payload()) {
        Some(Expression::Literal(_) | Expression::Name) => true,
        Some(Expression::Prefix { .. }) => {
            matches!(
                signed_literal(inputs, root),
                Some(LiteralKind::Integer(_) | LiteralKind::Float(_))
            ) || boolean_not_fallback(inputs, root, ty)
        }
        Some(Expression::Member { .. }) => copyable_field_projection_fallback(inputs, root, ty),
        Some(Expression::Binary { .. }) => pure_scalar_binary_fallback(inputs, root, ty),
        Some(Expression::If { .. }) => copyable_if_fallback(inputs, root, ty),
        _ => false,
    }
}

/// N03: Copyable Elvis 右侧允许纯条件 `if` 表达式回退（如 `if (b) 1 else 2` 或 `if (b) (a + 1) else (a - 1)`），
/// 条件与两个分支均须为 fall-through 的纯 Copyable 标量/字段/二元表达式，不含副作用或控制流转移。
pub(super) fn copyable_if_fallback(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
    payload: UnitTypeId,
) -> bool {
    use BuiltinType;
    if inputs.typed.copyability(payload) != Copyability::Copyable {
        return false;
    }
    let ast = inputs.parsed.ast();
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(else_branch),
        ..
    } = (match ast.expressions().get(source).ok().map(|n| n.payload()) {
        Some(payload) => payload,
        None => return false,
    })
    else {
        return false;
    };
    let Some(cond_ty) = inputs
        .typed
        .expression_type(at(*condition))
        .and_then(|t| inputs.concrete(t))
    else {
        return false;
    };
    if inputs.typed.types().get(cond_ty) != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        || inputs.typed.expression_falls_through(at(*condition)) != Some(true)
        || !pure_scalar_argument(inputs, *condition, cond_ty)
    {
        return false;
    }
    let branch_ok = |stmt: StatementId| -> bool {
        let inner = match ast.statements().get(stmt).ok().map(|n| n.payload()) {
            Some(Statement::Block { elements } | Statement::ControlBody { elements }) => {
                let [only] = elements.as_slice() else {
                    return false;
                };
                match ast.statements().get(*only).ok().map(|n| n.payload()) {
                    Some(Statement::Expression { expression }) => *expression,
                    _ => return false,
                }
            }
            Some(Statement::Expression { expression }) => *expression,
            _ => return false,
        };
        inputs.typed.expression_falls_through(at(inner)) == Some(true)
            && inputs
                .typed
                .expression_type(at(inner))
                .and_then(|t| inputs.concrete(t))
                == Some(payload)
            && (pure_scalar_argument(inputs, inner, payload)
                || copyable_if_fallback(inputs, inner, payload)
                || crate::ssa::borrow_result_support::ungroup(inputs.parsed, inner, inputs.span)
                    .is_ok_and(|root| {
                        super::copyable_call_temporary(inputs, root, inner, payload, false)
                    }))
    };
    branch_ok(*then_branch) && branch_ok(*else_branch)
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
        == Some(&UnitTypeKind::Nullable(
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
    let mut root = operand.expression();
    for _ in 0..64 {
        match ast.expressions().get(root).ok().map(|n| n.payload()) {
            Some(Expression::Group { expression, .. }) => root = *expression,
            _ => break,
        }
    }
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
