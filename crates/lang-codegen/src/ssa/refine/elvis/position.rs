//! Statement positions and call operands supported by Elvis joins.
use super::super::RefineInputs;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    ownership_checking::UnitReceiverOwnershipTarget,
    parser::{Expression, Item, LiteralKind, PrefixOperator, Statement, VariableKind},
    type_checking::{
        CallableResultSource, Copyability, ExpressionCategory, NominalKind, ParameterMode,
        UnitAggregateProjectionKind, UnitAggregateProjectionReceiver, UnitCallTarget,
        UnitExpressionId, UnitTypeId, UnitTypeKind,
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

/// One statement of a searched body: a `val` initializer, a `return` value, an
/// expression-statement call, a nested `block { }`, a loop body, or a
/// statement-position `if` / subject-less `when` whose branches are searched in turn.
fn statement_value(
    inputs: &RefineInputs<'_>,
    statement: StatementId,
    expression: ExpressionId,
) -> bool {
    let ast = inputs.parsed.ast();
    match ast.statements().get(statement).map(|node| node.payload()) {
        Ok(Statement::Block { .. } | Statement::ControlBody { .. }) => {
            top_level_value(inputs, statement, expression)
        }
        // SPEC-0964: the loop condition / source is evaluated before the body, so a
        // body statement starts without pending loans of its own.
        Ok(Statement::While { body, .. } | Statement::For { body, .. } | Statement::Loop { body, .. }) => {
            top_level_value(inputs, *body, expression)
        }
        Ok(Statement::LocalVariable { declaration }) => {
            ast.items().get(*declaration).is_ok_and(|item| {
                matches!(item.payload(),
                    Item::Variable { kind: VariableKind::Val, initializer, .. }
                        if value_or_elvis_chain(inputs, *initializer, expression))
            })
        }
        Ok(Statement::Expression {
            expression: statement,
        }) => match ast.expressions().get(*statement).map(|node| node.payload()) {
            Ok(Expression::Return {
                value: Some(value), ..
            }) => value_or_elvis_chain(inputs, *value, expression),
            Ok(Expression::Call { .. }) => call_argument(inputs, *statement, expression),
            Ok(Expression::If {
                then_branch,
                else_branch,
                ..
            }) => {
                top_level_value(inputs, *then_branch, expression)
                    || else_branch.is_some_and(|branch| statement_value(inputs, branch, expression))
            }
            // Only a subject-less `when`: a subject may keep a loan or payload view
            // open across the entries, which the join's entry checks refuse.
            Ok(Expression::When {
                subject: None,
                entries,
                ..
            }) => entries
                .iter()
                .any(|entry| top_level_value(inputs, entry.body, expression)),
            _ => false,
        },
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
                operator: lang_frontend::parser::BinaryOperator::Elvis,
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
        actual.value == expression || call_argument(inputs, actual.value, expression)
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
            Ok(Expression::Prefix { .. }) => matches!(
                signed_literal(inputs, root),
                Some(LiteralKind::Integer(_) | LiteralKind::Float(_))
            ),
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
    if let Some(lookup) = inputs.typed.map_get(id) {
        let is_named_receiver = lookup.receiver().source_unit() == inputs.source_unit
            && ungroup(lookup.receiver().expression()).is_ok_and(|r| {
                ast.expressions()
                    .get(r)
                    .is_ok_and(|n| matches!(n.payload(), Expression::Name))
            });
        return is_named_receiver && read(lookup.receiver()) && read(lookup.key());
    }
    if let Some(safe) = inputs.typed.safe_member(id) {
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
        Some(UnitTypeKind::Nominal { declaration, .. }) => inputs
            .typed
            .signatures()
            .declaration(*declaration)
            .and_then(|sig| sig.nominal())
            .is_some_and(|nominal| nominal.kind() == NominalKind::Class),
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
    use lang_frontend::type_checking::BuiltinType;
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
    use lang_frontend::type_checking::BuiltinType;
    let ast = inputs.parsed.ast();
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let is_scalar = |ty: UnitTypeId| {
        matches!(
            inputs.typed.types().get(ty),
            Some(lang_frontend::type_checking::UnitTypeKind::Builtin(builtin))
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
                is_pure_operand(inputs, *left, is_scalar, is_pure_op, depth + 1)
                    && is_pure_operand(inputs, *right, is_scalar, is_pure_op, depth + 1)
            }
            Some(Expression::Call { .. }) => {
                super::copyable_call_temporary(inputs, root, root, ty, false)
                    || checked_scalar_conversion_fallback(inputs, root, ty)
            }
            Some(Expression::Member { .. }) => {
                copyable_field_projection_fallback(inputs, root, ty)
            }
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
    let is_pure_nominal_eq = |left: ExpressionId, right: ExpressionId| {
        if inputs.typed.types().get(payload) != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean)) {
            return false;
        }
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
                        if parts.iter().all(|part| matches!(part, lang_frontend::parser::StringPart::Text(_))));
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
    };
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
                    && is_pure_nominal_eq(*left, *right)))
    )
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
    use lang_frontend::type_checking::BuiltinType;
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
                || copyable_if_fallback(inputs, inner, payload))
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
