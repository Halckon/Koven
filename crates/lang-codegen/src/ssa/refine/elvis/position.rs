//! Statement positions and call operands supported by Elvis joins.
use super::super::RefineInputs;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    ownership_checking::UnitReceiverOwnershipTarget,
    parser::{
        BinaryOperator, Expression, Item, LiteralKind, PrefixOperator, Statement, VariableKind,
        WhenCondition, WhenEntry,
    },
    type_checking::{
        CallableResultSource, Copyability, ExpressionCategory, NominalKind, ParameterMode,
        UnitAggregateProjectionKind, UnitAggregateProjectionReceiver, UnitCallTarget,
        UnitExpressionId, UnitInterpolationPart, UnitTypeId, UnitTypeKind,
    },
};

/// SPEC-0920/0922/0964: the Elvis is a statement-level `val` initializer or `return`
/// value of the block body, or the sole value of a call argument in such a position
/// (including an expression statement). It is reached only through nested `block { }`
/// bodies, the branches of statement-position `if` and subject-less `when`, and loop
/// bodies. Lambda bodies are never entered; a loop body only adds a loop frame whose
/// view marks the builder restores per edge and compares at the join.
pub(in crate::ssa::refine) fn top_level_value(
    inputs: &RefineInputs<'_>,
    body: StatementId,
    expression: ExpressionId,
) -> bool {
    let ast = inputs.parsed.ast();
    let elements = match ast.statements().get(body).map(|node| node.payload()) {
        Ok(Statement::Block { elements } | Statement::ControlBody { elements }) => elements,
        _ => return false,
    };
    elements
        .iter()
        .any(|statement| statement_value(inputs, *statement, expression))
}

fn ungroup_expr(inputs: &RefineInputs<'_>, expr: ExpressionId) -> ExpressionId {
    crate::ssa::borrow_result_support::ungroup(inputs.parsed, expr, inputs.span).unwrap_or(expr)
}

/// One statement of a searched body: a `val`/`var` initializer, a `return` value,
/// a plain reassignment, an expression-statement call, a nested `block { }`, a loop
/// body, or a statement-position `if` / subject-less `when` whose branches are searched.
fn statement_value(
    inputs: &RefineInputs<'_>,
    statement: StatementId,
    expression: ExpressionId,
) -> bool {
    let ast = inputs.parsed.ast();
    let matches_value = |value: ExpressionId| {
        let inner = ungroup_expr(inputs, value);
        value_or_elvis_chain(inputs, inner, expression)
            || call_argument(inputs, inner, expression)
            || interpolation_operand(inputs, inner, expression)
            || string_concat_operand(inputs, inner, expression)
    };
    match ast.statements().get(statement).map(|node| node.payload()) {
        Ok(Statement::Block { .. } | Statement::ControlBody { .. }) => {
            top_level_value(inputs, statement, expression)
        }
        // SPEC-0964: the loop condition / source is evaluated before the body, so a
        // body statement starts without pending loans of its own.
        Ok(
            Statement::While { body, .. }
            | Statement::For { body, .. }
            | Statement::Loop { body, .. },
        ) => top_level_value(inputs, *body, expression),
        Ok(Statement::LocalVariable { declaration }) => {
            ast.items().get(*declaration).is_ok_and(|item| {
                matches!(
                    item.payload(),
                    Item::Variable {
                        kind: VariableKind::Val | VariableKind::Var,
                        initializer,
                        ..
                    } if matches_value(*initializer)
                )
            })
        }
        Ok(Statement::Expression {
            expression: statement,
        }) => {
            let stmt_expr = ungroup_expr(inputs, *statement);
            match ast.expressions().get(stmt_expr).map(|node| node.payload()) {
                Ok(Expression::Return {
                    value: Some(value), ..
                }) => matches_value(*value),
                Ok(Expression::Call { .. }) => call_argument(inputs, stmt_expr, expression),
                Ok(Expression::Assignment {
                    target,
                    operator: lang_frontend::parser::AssignmentOperator::Assign,
                    value,
                    ..
                }) if ast
                    .expressions()
                    .get(*target)
                    .is_ok_and(|node| matches!(node.payload(), Expression::Name)) =>
                {
                    matches_value(*value)
                }
                Ok(Expression::If {
                    condition,
                    then_branch,
                    else_branch,
                    ..
                }) => {
                    condition_value(inputs, *condition, expression)
                        || top_level_value(inputs, *then_branch, expression)
                        || else_branch
                            .is_some_and(|branch| statement_value(inputs, branch, expression))
                }
                // Only a subject-less `when` searches entry bodies: a subject may keep a
                // loan or payload view open across the entries. The subject expression itself
                // runs before any entry, with no pending loans of its own.
                Ok(Expression::When {
                    subject, entries, ..
                }) => {
                    subject.is_some_and(|subject| condition_value(inputs, subject, expression))
                        || when_entry_condition_value(inputs, entries, expression)
                        || (subject.is_none()
                            && entries
                                .iter()
                                .any(|entry| top_level_value(inputs, entry.body, expression)))
                }
                _ => false,
            }
        }
        _ => false,
    }
}

/// N03: expression-body positions beyond the whole body or direct call arguments:
/// interpolation operands, equality comparison operands (e.g. `(maybe(k) ?: "no") == "ok"`),
/// and the tail value of `if` / subject-less `when` branches.
pub(super) fn expr_body_position(
    inputs: &RefineInputs<'_>,
    expr: ExpressionId,
    expression: ExpressionId,
) -> bool {
    if interpolation_operand(inputs, expr, expression)
        || string_concat_operand(inputs, expr, expression)
        || condition_value(inputs, expr, expression)
    {
        return true;
    }
    let ast = inputs.parsed.ast();
    let mut root = expr;
    while let Ok(Expression::Group { expression: inner }) =
        ast.expressions().get(root).map(|node| node.payload())
    {
        root = *inner;
    }
    match ast.expressions().get(root).ok().map(|node| node.payload()) {
        Some(Expression::If {
            condition,
            then_branch,
            else_branch,
            ..
        }) => {
            condition_value(inputs, *condition, expression)
                || control_branch_value(inputs, *then_branch, expression)
                || else_branch
                    .is_some_and(|branch| control_branch_value(inputs, branch, expression))
        }
        Some(Expression::When {
            subject, entries, ..
        }) => {
            subject.is_some_and(|subject| condition_value(inputs, subject, expression))
                || when_entry_condition_value(inputs, entries, expression)
                || (subject.is_none()
                    && entries
                        .iter()
                        .any(|entry| control_branch_value(inputs, entry.body, expression)))
        }
        _ => false,
    }
}

fn control_branch_value(
    inputs: &RefineInputs<'_>,
    branch: StatementId,
    expression: ExpressionId,
) -> bool {
    let ast = inputs.parsed.ast();
    let matches_tail = |value: ExpressionId| {
        let inner = ungroup_expr(inputs, value);
        inner == expression
            || call_argument(inputs, inner, expression)
            || expr_body_position(inputs, inner, expression)
    };
    match ast.statements().get(branch).map(|node| node.payload()) {
        Ok(Statement::ControlBody { elements } | Statement::Block { elements }) => {
            elements.last().is_some_and(|last| {
                match ast.statements().get(*last).map(|n| n.payload()) {
                    Ok(Statement::Expression { expression: value }) => matches_tail(*value),
                    _ => false,
                }
            })
        }
        Ok(Statement::Expression { expression: value }) => matches_tail(*value),
        _ => false,
    }
}

/// N03: `expression` is an `if` condition, a `when` subject, or the operand of an
/// equality comparison used in that position (with a simple literal/name on the left if
/// `expression` sits on the right).
fn condition_value(
    inputs: &RefineInputs<'_>,
    expr: ExpressionId,
    expression: ExpressionId,
) -> bool {
    let ast = inputs.parsed.ast();
    let ungroup = |mut id: ExpressionId| loop {
        match ast.expressions().get(id).ok()?.payload() {
            Expression::Group { expression } => id = *expression,
            _ => return Some(id),
        }
    };
    let Some(root) = ungroup(expr) else {
        return false;
    };
    if root == expression {
        return true;
    }
    match ast.expressions().get(root).ok().map(|node| node.payload()) {
        Some(Expression::Binary {
            left,
            operator: BinaryOperator::Equal | BinaryOperator::NotEqual,
            right,
            ..
        }) => {
            ungroup(*left) == Some(expression)
                || (ungroup(*right) == Some(expression)
                    && ungroup(*left).is_some_and(|l| {
                        ast.expressions().get(l).is_ok_and(|n| {
                            matches!(n.payload(), Expression::Literal(_) | Expression::Name)
                        })
                    }))
        }
        _ => false,
    }
}

/// N03: 目标表达式是 `root` 本身、`root` 的准入调用实参，或外层 Elvis 右侧链中的一环
/// （如 `f(a) ?: g(b) ?: "c"` 中内层的 `g(b) ?: "c"`）。
pub(super) fn value_or_elvis_chain(
    inputs: &RefineInputs<'_>,
    mut root: ExpressionId,
    expression: ExpressionId,
) -> bool {
    let ast = inputs.parsed.ast();
    for _ in 0..64 {
        if root == expression || call_argument(inputs, root, expression) {
            return true;
        }
        match ast.expressions().get(root).ok().map(|node| node.payload()) {
            Some(Expression::Group { expression: inner }) => root = *inner,
            Some(Expression::Binary {
                operator: BinaryOperator::Elvis,
                right,
                ..
            }) => root = *right,
            _ => return false,
        }
    }
    false
}

/// SPEC-0964: `expression` is a positional, unmarked actual of a direct top-level or
/// external declaration call without receiver or type arguments (possibly nested in
/// such calls). Every earlier actual is a Copyable literal or name read, so at most
/// their argument loans are pending when the Elvis is lowered and no owned temporary
/// is; the Elvis result is then an ordinary argument temporary whose cleanup the
/// frontend plans at the call.
pub(super) fn call_argument(
    inputs: &RefineInputs<'_>,
    call: ExpressionId,
    expression: ExpressionId,
) -> bool {
    let ast = inputs.parsed.ast();
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let call = ungroup_expr(inputs, call);
    let Ok(Expression::Call { arguments, .. }) =
        ast.expressions().get(call).map(|node| node.payload())
    else {
        return false;
    };
    let Some(descriptor) = inputs.typed.call(at(call)) else {
        return false;
    };
    // The Elvis is this actual, or sits (recursively) in an admitted actual of a call
    // passed here, as in `println(name(tag(k) ?: Tag("d")))`.
    let Some(position) = arguments.iter().position(|actual| {
        let value = ungroup_expr(inputs, actual.value);
        value == expression
            || call_argument(inputs, value, expression)
            || interpolation_operand(inputs, value, expression)
    }) else {
        return false;
    };
    let actual = &arguments[position];
    let simple_read = |mut expr: ExpressionId| loop {
        match ast.expressions().get(expr).map(|node| node.payload()) {
            Ok(Expression::Group { expression }) => expr = *expression,
            Ok(Expression::Literal(_) | Expression::Name) => return true,
            _ => return false,
        }
    };
    matches!(
        descriptor.target(),
        UnitCallTarget::Declaration(_) | UnitCallTarget::External(_)
    ) && descriptor.receiver().is_none()
        && descriptor.instance().type_arguments().is_empty()
        && arguments.len() == descriptor.arguments().len()
        && actual.named_prefix.is_none()
        && actual.mode_marker.is_none()
        && descriptor
            .arguments()
            .iter()
            .enumerate()
            .all(|(index, argument)| {
                argument.argument_index() == index
                    && argument.parameter_index() == index
                    && !argument.crosses_thread()
                    && matches!(
                        argument.mode(),
                        ParameterMode::Value | ParameterMode::Borrow
                    )
                    && (index >= position
                        || (inputs.typed.copyability(argument.parameter_type())
                            == Copyability::Copyable
                            && simple_read(arguments[index].value)))
            })
}

/// N03: `expression` is a `Format` operand of a string interpolation, or sits inside a
/// call argument (or nested interpolation) inside one. Earlier interpolation parts have
/// already finished lowering before this operand begins.
pub(super) fn interpolation_operand(
    inputs: &RefineInputs<'_>,
    expr: ExpressionId,
    expression: ExpressionId,
) -> bool {
    let at = |id| UnitExpressionId::new(inputs.source_unit, id);
    let expr = ungroup_expr(inputs, expr);
    let Some(parts) = inputs.typed.interpolation_plan(at(expr)) else {
        return false;
    };
    parts.iter().any(|part| match *part {
        UnitInterpolationPart::Format { operand, .. }
            if operand.source_unit() == inputs.source_unit =>
        {
            let target = ungroup_expr(inputs, operand.expression());
            target == expression
                || call_argument(inputs, target, expression)
                || interpolation_operand(inputs, target, expression)
        }
        _ => false,
    })
}

/// N03: `expression` is an operand of a `String` `+` concatenation (left side, or right
/// side after a plain literal/name/string).
pub(super) fn string_concat_operand(
    inputs: &RefineInputs<'_>,
    expr: ExpressionId,
    expression: ExpressionId,
) -> bool {
    let ast = inputs.parsed.ast();
    let ungroup = |mut id: ExpressionId| loop {
        match ast.expressions().get(id).ok()?.payload() {
            Expression::Group { expression } => id = *expression,
            _ => return Some(id),
        }
    };
    let Some(root) = ungroup(expr) else {
        return false;
    };
    let at = |id| UnitExpressionId::new(inputs.source_unit, id);
    let is_string = inputs
        .typed
        .expression_type(at(root))
        .and_then(|t| inputs.concrete(t))
        .is_some_and(|t| {
            matches!(
                inputs.typed.types().get(t),
                Some(UnitTypeKind::Builtin(
                    lang_frontend::type_checking::BuiltinType::String
                ))
            )
        });
    if !is_string {
        return false;
    }
    match ast.expressions().get(root).ok().map(|node| node.payload()) {
        Some(Expression::Binary {
            left,
            operator: BinaryOperator::Add,
            right,
            ..
        }) => {
            ungroup(*left) == Some(expression)
                || ungroup(*left).is_some_and(|l| string_concat_operand(inputs, l, expression))
                || (ungroup(*right) == Some(expression)
                    && ungroup(*left).is_some_and(|l| {
                        ast.expressions().get(l).is_ok_and(|n| {
                            matches!(
                                n.payload(),
                                Expression::Literal(_)
                                    | Expression::Name
                                    | Expression::String { .. }
                            )
                        })
                    }))
        }
        _ => false,
    }
}

/// Prefixes may only wrap a literal, never an effectful operand.
pub(super) fn signed_literal(inputs: &RefineInputs<'_>, root: ExpressionId) -> Option<LiteralKind> {
    let ast = inputs.parsed.ast();
    let Expression::Prefix {
        operator: PrefixOperator::Plus | PrefixOperator::Minus,
        operand,
        ..
    } = ast.expressions().get(root).ok()?.payload()
    else {
        return None;
    };
    let operand =
        crate::ssa::borrow_result_support::ungroup(inputs.parsed, *operand, inputs.span).ok()?;
    match ast.expressions().get(operand).ok()?.payload() {
        Expression::Literal(kind) => Some(*kind),
        _ => None,
    }
}

/// Inside an outer miss, admit scalar reads and calls with scalar actuals.
/// A checked operation can hide a write or a move in either operand.
pub(super) fn nested_scalar_source(inputs: &RefineInputs<'_>, source: ExpressionId) -> bool {
    let ast = inputs.parsed.ast();
    let ungroup =
        |expr| crate::ssa::borrow_result_support::ungroup(inputs.parsed, expr, inputs.span);
    let read = |id: UnitExpressionId| {
        if id.source_unit() != inputs.source_unit
            || inputs.typed.expression_falls_through(id) != Some(true)
        {
            return false;
        }
        let Ok(root) = ungroup(id.expression()) else {
            return false;
        };
        match ast.expressions().get(root).map(|node| node.payload()) {
            Ok(Expression::Name | Expression::Literal(_)) => true,
            Ok(Expression::Prefix { .. }) => {
                matches!(
                    signed_literal(inputs, root),
                    Some(LiteralKind::Integer(_) | LiteralKind::Float(_))
                ) || pure_copyable_read(inputs, root, 0)
            }
            Ok(Expression::Binary {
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
                ..
            }) => pure_copyable_read(inputs, root, 0),
            Ok(Expression::Call { .. }) => inputs.typed.expression_type(id).is_some_and(|ty| {
                super::copyable_call_temporary(inputs, root, id.expression(), ty, false)
            }),
            _ => false,
        }
    };
    let id = UnitExpressionId::new(inputs.source_unit, source);
    if let Some(lookup) = inputs.typed.container_get_or_null(id) {
        // The lookup already checks its shared loan. On a conditional edge,
        // borrow only an existing root and apply the same read rules to the index.
        return inputs.owned.receiver_fact(id).is_some_and(|fact| {
            matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                if place.is_root() && inputs.typed.symbol_type(place.root()) == Some(lookup.container_type()))
        }) && read(lookup.receiver()) && read(lookup.index());
    }
    if let Some((receiver, key)) = inputs
        .typed
        .map_get(id)
        .map(|lookup| (lookup.receiver(), lookup.key()))
        .or_else(|| {
            inputs
                .typed
                .map_remove(id)
                .map(|rem| (rem.receiver(), rem.key()))
        })
    {
        let is_named_receiver = receiver.source_unit() == inputs.source_unit
            && ungroup(receiver.expression()).is_ok_and(|r| {
                ast.expressions()
                    .get(r)
                    .is_ok_and(|n| matches!(n.payload(), Expression::Name))
            });
        return is_named_receiver && read(receiver) && read(key);
    }
    if let Some(safe) = inputs.typed.safe_member(id) {
        return read(safe.receiver());
    }
    if let Some(safe) = inputs.typed.safe_size(id) {
        return read(safe.receiver());
    }
    if let Some(projection) = inputs.typed.aggregate_projection(id)
        && projection.kind() == UnitAggregateProjectionKind::Field
        && let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver()
    {
        return read(receiver);
    }
    if let Some(wrapper) = inputs
        .typed
        .expression_type(id)
        .and_then(|ty| inputs.concrete(ty))
        && is_safe_call_temporary(inputs, source, source, wrapper)
    {
        let receiver = match ast.expressions().get(source).ok().map(|n| n.payload()) {
            Some(Expression::Call { callee, .. }) => {
                ast.expressions()
                    .get(*callee)
                    .ok()
                    .and_then(|n| match n.payload() {
                        Expression::Member {
                            receiver,
                            safe: true,
                            ..
                        } => Some(*receiver),
                        _ => None,
                    })
            }
            Some(Expression::Member {
                receiver,
                safe: true,
                ..
            }) => Some(*receiver),
            _ => None,
        };
        return receiver.is_some_and(|r| read(UnitExpressionId::new(inputs.source_unit, r)))
            && inputs.typed.call(id).is_some_and(|call| {
                call.arguments().is_empty() || super::scalar_call_arguments(inputs, source)
            });
    }
    match inputs.typed.integer_operation(id) {
        Some(op) => read(op.receiver()) && op.argument().is_none_or(read),
        None => read(id),
    }
}

/// SPEC-1052: the single named class root is lent to the left call only.
pub(super) fn shared_class_argument(inputs: &RefineInputs<'_>, source: ExpressionId) -> Option<()> {
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let ast = inputs.parsed.ast();
    let Expression::Call { arguments, .. } = ast.expressions().get(source).ok()?.payload() else {
        return None;
    };
    let ([actual], [arg]) = (
        arguments.as_slice(),
        inputs.typed.call(at(source))?.arguments(),
    ) else {
        return None;
    };
    let operand = at(actual.value);
    let root = crate::ssa::borrow_result_support::ungroup(inputs.parsed, actual.value, inputs.span)
        .ok()?;
    let node = ast.expressions().get(root).ok()?;
    let span = node.span();
    let symbol = *inputs.references.get(&(span.start(), span.end()))?;
    let ty = inputs.concrete(arg.parameter_type())?;
    let UnitTypeKind::Nominal { declaration, .. } = inputs.typed.types().get(ty)? else {
        return None;
    };
    (inputs
        .typed
        .signatures()
        .declaration(*declaration)?
        .nominal()?
        .kind()
        == NominalKind::Class
        && matches!(node.payload(), Expression::Name)
        && actual.mode_marker.is_none()
        && arg.argument_index() == 0
        && arg.parameter_index() == 0
        && arg.mode() == ParameterMode::Borrow
        && !arg.crosses_thread()
        && inputs.concrete(inputs.typed.symbol_type(symbol)?) == Some(ty)
        && inputs.concrete(inputs.typed.expression_type(operand)?) == Some(ty)
        && inputs.typed.expression_falls_through(operand) == Some(true)
        && inputs.owned.call_argument_completed(operand)
        && inputs.has_shared_call_place(at(source), operand, symbol, &[]))
    .then_some(())
}

/// N03: 安全方法调用（`r?.method(...)`）或安全扩展属性（`r?.prop`）同样产生一次求值的自有可空临时值。
pub(super) fn is_safe_call_temporary(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
    left: ExpressionId,
    wrapper: UnitTypeId,
) -> bool {
    let ast = inputs.parsed.ast();
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let Ok(node) = ast.expressions().get(source) else {
        return false;
    };
    let is_safe = match node.payload() {
        Expression::Call { callee, .. } => ast
            .expressions()
            .get(*callee)
            .is_ok_and(|n| matches!(n.payload(), Expression::Member { safe: true, .. })),
        Expression::Member { safe: true, .. } => true,
        _ => false,
    };
    if !is_safe {
        return false;
    }
    let Some(call) = inputs.typed.call(at(source)) else {
        return false;
    };
    inputs.typed.expression_category(at(source)) == Some(ExpressionCategory::Temporary)
        && inputs.typed.expression_falls_through(at(source)) == Some(true)
        && inputs.typed.expression_falls_through(at(left)) == Some(true)
        && matches!(
            call.target(),
            UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
        )
        && call.receiver().is_some()
        && !call.aborts()
        && call.result_source() == CallableResultSource::Owned
        && inputs
            .typed
            .expression_type(at(source))
            .and_then(|ty| inputs.concrete(ty))
            == Some(wrapper)
}

/// N03: 自有 MoveOnly 非资源可空调用临时值（含 `r?.method(...)` 与普通调用）配发散右侧
/// （`return ...` / `break` / `continue` / `error(...)`）。
pub(super) fn owned_diverging_call_elvis(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
) -> Option<(ExpressionId, UnitTypeId, bool)> {
    use lang_frontend::{
        ownership_checking::{UnitDropPoint, UnitDropTarget},
        type_checking::{BuiltinType, NominalKind, UnitTypeKind},
    };
    if inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || inputs.constant_owned.is_some()
    {
        return None;
    }
    let ast = inputs.parsed.ast();
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let mut source = left;
    while let Expression::Group { expression } = ast.expressions().get(source).ok()?.payload() {
        source = *expression;
    }
    if inputs.typed.expression_category(at(source)) != Some(ExpressionCategory::Temporary)
        || inputs.typed.expression_falls_through(at(source)) != Some(true)
        || inputs.typed.expression_falls_through(at(left)) != Some(true)
        || inputs.typed.expression_falls_through(at(right)) != Some(false)
        || inputs.typed.expression_falls_through(at(expression)) != Some(true)
    {
        return None;
    }
    let payload = inputs.concrete(inputs.typed.expression_type(at(expression))?)?;
    let nullable = inputs.concrete(inputs.typed.expression_type(at(left))?)?;
    if inputs.typed.types().get(nullable) != Some(&UnitTypeKind::Nullable(payload))
        || inputs.typed.copyability(payload) != Copyability::MoveOnly
    {
        return None;
    }
    let payload_ok = match inputs.typed.types().get(payload) {
        Some(UnitTypeKind::Builtin(BuiltinType::String)) => true,
        Some(UnitTypeKind::Intrinsic { constructor, .. }) => matches!(
            constructor,
            lang_frontend::type_checking::IntrinsicTypeConstructor::List
                | lang_frontend::type_checking::IntrinsicTypeConstructor::MutableList
                | lang_frontend::type_checking::IntrinsicTypeConstructor::Array
                | lang_frontend::type_checking::IntrinsicTypeConstructor::Map
                | lang_frontend::type_checking::IntrinsicTypeConstructor::MutableMap
        ),
        Some(UnitTypeKind::Nominal { declaration, .. }) => inputs
            .typed
            .signatures()
            .declaration(*declaration)
            .and_then(|sig| sig.nominal())
            .is_some_and(|nominal| {
                matches!(nominal.kind(), NominalKind::Class | NominalKind::EnumClass)
            }),
        _ => false,
    };
    if !payload_ok {
        return None;
    }
    let call = inputs.typed.call(at(source))?;
    let safe_call = is_safe_call_temporary(inputs, source, left, nullable);
    let ordinary_call = matches!(
        ast.expressions().get(source).ok()?.payload(),
        Expression::Call { .. }
    ) && matches!(
        call.target(),
        UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
    ) && !call.aborts()
        && call.result_source() == CallableResultSource::Owned
        && inputs.concrete(call.return_type()) == Some(nullable)
        && inputs.owned.call_may_dispatch(at(source)) == Some(true);
    if !(safe_call || ordinary_call) {
        return None;
    }
    // 非空边由 Elvis 接管载荷，因此 `source` 不应再被安排普通的表达式后析构。
    let has_after_drop = inputs.owned.drops().iter().any(|drop| {
        drop.target() == UnitDropTarget::Temporary(at(source))
            && matches!(drop.point(), UnitDropPoint::AfterExpression(_))
    });
    if has_after_drop {
        return None;
    }
    let transfer_point = UnitDropPoint::ControlTransfer(at(right));
    let explicit_transfer_drop = inputs.owned.drops().iter().any(|drop| {
        drop.point() == transfer_point
            && drop.target() == UnitDropTarget::Temporary(at(source))
            && !drop.is_conditional_temporary()
    });
    Some((source, payload, !explicit_transfer_drop))
}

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
        Ok(Expression::Call { arguments, .. }) => arguments.iter().all(|arg| {
            arg.mode_marker.is_none()
                && (pure_copyable_read(inputs, arg.value, 0)
                    || pure_scalar_argument(inputs, arg.value))
        }),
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
    inputs
        .typed
        .integer_range_operation(at)
        .is_some_and(|op| {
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

/// 构造实参中的纯标量表达式：标量调用、`if`/`when` 与算术，不移动或改写调用方存储。
fn pure_scalar_argument(inputs: &RefineInputs<'_>, expr: ExpressionId) -> bool {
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

pub(super) use super::fallback::{boolean_fallback, copyable_control_lhs, scalar_binary_fallback};

/// N03/L20: `Map.get` and `MutableMap.remove` share the same nullable Copyable lookup join.
pub(super) fn map_lookup_or_remove(
    inputs: &RefineInputs<'_>,
    source: UnitExpressionId,
) -> Option<(UnitExpressionId, UnitTypeId, UnitTypeId)> {
    inputs
        .typed
        .map_get(source)
        .map(|lookup| {
            (
                lookup.expression(),
                lookup.value_type(),
                lookup.result_type(),
            )
        })
        .or_else(|| {
            inputs
                .typed
                .map_remove(source)
                .map(|rem| (rem.expression(), rem.value_type(), rem.result_type()))
        })
}

fn when_entry_condition_value(
    inputs: &RefineInputs<'_>,
    entries: &[WhenEntry],
    expression: ExpressionId,
) -> bool {
    entries.iter().any(|entry| {
        entry.conditions.iter().any(|condition| {
            matches!(
                condition,
                WhenCondition::Expression(candidate)
                    if value_or_elvis_chain(inputs, *candidate, expression)
            )
        })
    })
}
