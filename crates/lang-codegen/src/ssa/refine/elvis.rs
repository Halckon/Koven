//! Shared admission receipts for the supported Elvis shapes.
#[cfg(test)]
mod cleanup_work;
use super::{RefineBody, RefineInputs};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::{Expression, Item, LiteralKind, PrefixOperator, Statement, StringPart, VariableKind},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ExpressionCategory, NominalKind,
        ParameterMode, UnitCallTarget, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

/// A checked bottom-nullable has no non-null payload to store.
pub(super) fn is_null_only(inputs: &RefineInputs<'_>, ty: UnitTypeId) -> bool {
    let types = inputs.typed.types();
    matches!(types.get(ty), Some(UnitTypeKind::Nullable(inner))
        if types.get(*inner) == Some(&UnitTypeKind::Builtin(BuiltinType::Nothing)))
}

/// The declaration may be omitted only when establishing it cannot run code.
pub(super) fn storage_free_null_local(
    inputs: &RefineInputs<'_>,
    kind: VariableKind,
    ty: UnitTypeId,
    initializer: ExpressionId,
) -> bool {
    kind == VariableKind::Val
        && is_null_only(inputs, ty)
        && inputs
            .typed
            .expression_type(UnitExpressionId::new(inputs.source_unit, initializer))
            .is_some_and(|ty| is_null_only(inputs, ty))
        && crate::ssa::lowering_support::is_null_literal(inputs.parsed, initializer)
}

fn null_local_operand(
    inputs: &RefineInputs<'_>,
    left: ExpressionId,
    storage_free: impl FnOnce(UnitSymbolId) -> bool,
) -> bool {
    let Ok(node) = inputs.parsed.ast().expressions().get(left) else {
        return false;
    };
    let span = node.span();
    matches!(node.payload(), Expression::Name)
        && inputs
            .typed
            .expression_type(UnitExpressionId::new(inputs.source_unit, left))
            .is_some_and(|ty| is_null_only(inputs, ty))
        && inputs
            .references
            .get(&(span.start(), span.end()))
            .copied()
            .is_some_and(storage_free)
}

/// A known-null local cannot bypass a bare return.
pub(super) fn null_local_returns(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
    storage_free: impl FnOnce(UnitSymbolId) -> bool,
) -> bool {
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    inputs.typed.expression_falls_through(at(expression)) == Some(false)
        && inputs.typed.expression_falls_through(at(right)) == Some(false)
        && inputs
            .parsed
            .ast()
            .expressions()
            .get(right)
            .is_ok_and(|node| matches!(node.payload(), Expression::Return { value: None, .. }))
        && null_local_operand(inputs, left, storage_free)
}

/// Matches the frontend's RHS-only callable delivery. The concrete lambda,
/// not the result's abstract function type, defines the SSA representation.
pub(super) fn null_local_closure(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
    storage_free: impl FnOnce(UnitSymbolId) -> bool,
) -> Option<ExpressionId> {
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let ty = inputs.typed.expression_type(at(expression))?;
    if inputs.typed.expression_type(at(right)) != Some(ty)
        || !matches!(
            inputs.typed.types().get(ty),
            Some(UnitTypeKind::Function { .. })
        )
        || inputs.typed.expression_falls_through(at(expression)) != Some(true)
        || !null_local_operand(inputs, left, storage_free)
    {
        return None;
    }
    let mut root = right;
    loop {
        match inputs.parsed.ast().expressions().get(root).ok()?.payload() {
            Expression::Group { expression } => root = *expression,
            Expression::Lambda { .. } if inputs.callables.contains_key(&at(root)) => {
                return Some(root);
            }
            _ => return None,
        }
    }
}

/// Ordinary value and shared-borrow Int? parameters can provide a Copyable inline value.
pub(super) fn returning_scalar_parameter(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
) -> Option<UnitTypeId> {
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let ast = inputs.parsed.ast();
    let types = inputs.typed.types();
    let node = ast.expressions().get(left).ok()?;
    if !matches!(node.payload(), Expression::Name)
        || !matches!(
            ast.expressions().get(right).ok()?.payload(),
            Expression::Return { value: None, .. }
        )
        || types.get(inputs.return_type) != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        || inputs.typed.expression_falls_through(at(right)) != Some(false)
        || inputs.typed.expression_falls_through(at(expression)) != Some(true)
        || inputs.typed.non_null_use(at(left)).is_some()
    {
        return None;
    }
    let span = node.span();
    let symbol = inputs.references.get(&(span.start(), span.end()))?;
    if !inputs
        .parameters
        .iter()
        .zip(&inputs.modes)
        .any(|(parameter, mode)| {
            parameter == symbol && matches!(mode, ParameterMode::Value | ParameterMode::Borrow)
        })
    {
        return None;
    }
    let payload = inputs.typed.expression_type(at(expression))?;
    let wrapper = inputs.typed.expression_type(at(left))?;
    (types.get(payload) == Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        && types.get(wrapper) == Some(&UnitTypeKind::Nullable(payload))
        && inputs.typed.copyability(wrapper) == Copyability::Copyable)
        .then_some(payload)
}

/// A Copyable join using an existing nullable representation and a checked fallback:
/// a parameter, a local slot, a completed Map lookup, or a checked `getOrNull`.
pub(super) fn copyable_value_join(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
    has_initialized_local: impl FnOnce(UnitSymbolId) -> bool,
) -> Option<UnitTypeId> {
    let ast = inputs.parsed.ast();
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let ungroup = |mut expr| {
        while let Expression::Group { expression } = ast.expressions().get(expr).ok()?.payload() {
            expr = *expression;
        }
        Some(expr)
    };
    let signed_integer_literal = |expr| {
        let Some(expr) = ungroup(expr) else {
            return false;
        };
        let Ok(node) = ast.expressions().get(expr) else {
            return false;
        };
        let Expression::Prefix {
            operator: PrefixOperator::Plus | PrefixOperator::Minus,
            operand,
            ..
        } = node.payload()
        else {
            return false;
        };
        ungroup(*operand).is_some_and(|operand| {
            ast.expressions().get(operand).is_ok_and(|node| {
                matches!(node.payload(), Expression::Literal(LiteralKind::Integer(_)))
            })
        })
    };
    let is_scalar = |kind: &UnitTypeKind| {
        matches!(kind, UnitTypeKind::Builtin(builtin)
            if matches!(builtin, BuiltinType::Boolean | BuiltinType::Char)
                || crate::ssa::lowering_support::is_integer_builtin(*builtin)
                || crate::ssa::lowering_support::is_float_builtin(*builtin))
    };
    let payload = inputs.typed.expression_type(at(expression))?;
    let wrapper = inputs.typed.expression_type(at(left))?;
    let types = inputs.typed.types();
    let kind = types.get(payload)?;
    let scalar = is_scalar(kind);
    let integer = matches!(kind, UnitTypeKind::Builtin(builtin)
        if crate::ssa::lowering_support::is_integer_builtin(*builtin));
    if inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || types.get(wrapper) != Some(&UnitTypeKind::Nullable(payload))
        || inputs.typed.copyability(wrapper) != Copyability::Copyable
    {
        return None;
    }
    let lookup_payload_supported = || {
        scalar
            || match kind {
                UnitTypeKind::Builtin(BuiltinType::IntRange | BuiltinType::LongRange) => true,
                UnitTypeKind::Nominal { declaration, .. } => inputs
                    .typed
                    .signatures()
                    .declaration(*declaration)
                    .and_then(|signature| signature.nominal())
                    .is_some_and(|nominal| {
                        matches!(
                            nominal.kind(),
                            NominalKind::ValueClass | NominalKind::EnumClass
                        )
                    }),
                _ => false,
            }
    };
    let source = ungroup(left)?;
    let map_lookup = inputs.typed.map_get(at(source));
    let mut local_slot = false;
    let call_temporary = scalar
        && (copyable_call_temporary(inputs, source, left, wrapper)
            // SPEC-0931：`?.` 的结果同样是一次求值的自有 Copyable 可空值。
            || inputs
                .typed
                .safe_member(at(source))
                .is_some_and(|fact| fact.result_type() == wrapper));
    if call_temporary {
        // SPEC-0921：左侧调用临时值已由普通调用 lowering 求值一次，结果是自有的
        // Copyable 可空值，汇合不需要额外清理。
    } else if let Some(lookup) = inputs.typed.container_get_or_null(at(source)) {
        if !lookup_payload_supported()
            || lookup.expression() != at(source)
            || lookup.result_type() != wrapper
        {
            return None;
        }
        if !inputs.typed.expression_falls_through(at(left))? {
            // A returning index exits before a lookup result can reach the fallback.
            return Some(payload);
        }
    } else if let Some(lookup) = map_lookup {
        if !lookup_payload_supported()
            || lookup.expression() != at(source)
            || lookup.value_type() != payload
            || lookup.result_type() != wrapper
            || inputs.typed.expression_falls_through(at(left)) != Some(true)
        {
            return None;
        }
    } else {
        if !scalar {
            return None;
        }
        local_slot = copyable_local_nullable_slot(inputs, source, left, wrapper);
        if !local_slot {
            let node = ast.expressions().get(source).ok()?;
            if !matches!(node.payload(), Expression::Name)
                || inputs.typed.non_null_use(at(source)).is_some()
            {
                return None;
            }
            let span = node.span();
            let symbol = inputs.references.get(&(span.start(), span.end()))?;
            if matches!(kind, UnitTypeKind::Builtin(BuiltinType::Int))
                && inputs.typed.symbol_type(*symbol) == Some(wrapper)
                && has_initialized_local(*symbol)
            {
                return (inputs.typed.expression_falls_through(at(left)) == Some(true)
                    && inputs.typed.expression_type(at(right)) == Some(payload)
                    && inputs.typed.expression_falls_through(at(right)) == Some(true)
                    && signed_integer_literal(right))
                .then_some(payload);
            }
            let RefineBody::Expression(body) = inputs.body else {
                return None;
            };
            if ungroup(body)? != expression
                || inputs.return_type != payload
                || !inputs
                    .parameters
                    .iter()
                    .zip(&inputs.modes)
                    .any(|(parameter, mode)| {
                        parameter == symbol
                            && matches!(mode, ParameterMode::Value | ParameterMode::Borrow)
                    })
            {
                return None;
            }
        }
    }
    if inputs.typed.expression_type(at(right)) != Some(payload)
        || inputs.typed.expression_falls_through(at(right)) != Some(true)
    {
        return None;
    }
    // The fallback cannot move or rebind any of the caller's locals.
    let source = ungroup(right)?;
    match ast.expressions().get(source).ok()?.payload() {
        Expression::Literal(_) | Expression::Name => Some(payload),
        Expression::Prefix { .. }
            if (map_lookup.is_some() || local_slot || call_temporary)
                && integer
                && signed_integer_literal(source) =>
        {
            Some(payload)
        }
        Expression::Call { arguments, .. } => {
            let call = inputs.typed.call(at(source))?;
            // This lazy edge may evaluate pure scalar reads but cannot mutate
            // caller storage or introduce a move-only argument retirement.
            let scalar_arguments = (map_lookup.is_some() || local_slot || call_temporary)
                && scalar_call_arguments(inputs, source);
            // Reuse ordinary call lowering for a fresh borrowed String.
            // The normal planner must already close the borrow and retire
            // its temporary entirely inside the absent branch.
            let closed_string = (map_lookup.is_some() || local_slot)
                && matches!((arguments.as_slice(), call.arguments()), ([actual], [arg])
                    if actual.mode_marker.is_none() && actual.named_prefix.is_none()
                        && arg.argument_index() == 0 && arg.parameter_index() == 0
                        && arg.mode() == ParameterMode::Borrow && !arg.crosses_thread()
                        && types.get(arg.parameter_type()) == Some(&UnitTypeKind::Builtin(BuiltinType::String))
                        && inputs.typed.expression_type(at(actual.value)) == Some(arg.parameter_type())
                        && inputs.typed.expression_category(at(actual.value)) == Some(ExpressionCategory::Temporary)
                        && inputs.typed.expression_falls_through(at(actual.value)) == Some(true)
                        && inputs.owned.call_argument_completed(at(actual.value))
                        && ast.expressions().get(actual.value).is_ok_and(|node|
                            matches!(node.payload(), Expression::String { parts }
                                if parts.iter().all(|part| matches!(part, StringPart::Text(_)))))
                        && inputs.closed_shared_temporary_argument(at(source), at(actual.value)));
            (matches!(call.target(), UnitCallTarget::Declaration(_))
                && call.receiver().is_none()
                && (call.arguments().is_empty() || scalar_arguments || closed_string)
                && call.return_type() == payload
                && call.result_source() == CallableResultSource::Owned
                && inputs.owned.call_may_dispatch(at(source)) == Some(true))
            .then_some(payload)
        }
        _ => None,
    }
}

/// Every actual of the call at `source` is a positional, Copyable scalar literal or
/// name read: evaluating it cannot mutate caller storage or retire a MoveOnly owner.
fn scalar_call_arguments(inputs: &RefineInputs<'_>, source: ExpressionId) -> bool {
    let ast = inputs.parsed.ast();
    let types = inputs.typed.types();
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let Ok(node) = ast.expressions().get(source) else {
        return false;
    };
    let (Expression::Call { arguments, .. }, Some(call)) =
        (node.payload(), inputs.typed.call(at(source)))
    else {
        return false;
    };
    let simple_read = |mut expr: ExpressionId| loop {
        match ast.expressions().get(expr).map(|node| node.payload()) {
            Ok(Expression::Group { expression }) => expr = *expression,
            Ok(Expression::Literal(_) | Expression::Name) => return true,
            _ => return false,
        }
    };
    arguments.len() == call.arguments().len()
        && call
            .arguments()
            .iter()
            .enumerate()
            .all(|(index, argument)| {
                let Some(actual) = arguments.get(index) else {
                    return false;
                };
                let ty = argument.parameter_type();
                let expression = at(actual.value);
                actual.mode_marker.is_none()
                    && actual.named_prefix.is_none()
                    && argument.argument_index() == index
                    && argument.parameter_index() == index
                    && matches!(
                        argument.mode(),
                        ParameterMode::Value | ParameterMode::Borrow
                    )
                    && !argument.crosses_thread()
                    && types.get(ty).is_some_and(|kind| {
                        matches!(kind,
                        UnitTypeKind::Builtin(builtin)
                            if matches!(builtin, BuiltinType::Boolean | BuiltinType::Char)
                                || crate::ssa::lowering_support::is_integer_builtin(*builtin)
                                || crate::ssa::lowering_support::is_float_builtin(*builtin))
                    })
                    && inputs.typed.copyability(ty) == Copyability::Copyable
                    && inputs.typed.expression_type(expression) == Some(ty)
                    && inputs.typed.expression_falls_through(expression) == Some(true)
                    && inputs.owned.call_argument_completed(expression)
                    && simple_read(actual.value)
            })
}

/// SPEC-0921: the left operand is a direct call to a top-level declaration whose owned
/// result is exactly the Copyable nullable wrapper; its actuals are scalar reads.
fn copyable_call_temporary(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
    left: ExpressionId,
    wrapper: UnitTypeId,
) -> bool {
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let Some(call) = inputs.typed.call(at(source)) else {
        return false;
    };
    inputs.typed.expression_category(at(source)) == Some(ExpressionCategory::Temporary)
        && inputs.typed.expression_falls_through(at(source)) == Some(true)
        && inputs.typed.expression_falls_through(at(left)) == Some(true)
        && matches!(call.target(), UnitCallTarget::Declaration(_))
        && call.receiver().is_none()
        && call.instance().type_arguments().is_empty()
        && !call.aborts()
        && call.result_source() == CallableResultSource::Owned
        && call.return_type() == wrapper
        && inputs.owned.call_may_dispatch(at(source)) == Some(true)
        && (call.arguments().is_empty() || scalar_call_arguments(inputs, source))
}

pub(super) fn initialized_int_val(
    inputs: &RefineInputs<'_>,
    kind: VariableKind,
    declared: UnitTypeId,
    initializer: ExpressionId,
) -> bool {
    let types = inputs.typed.types();
    kind == VariableKind::Val
        && matches!(types.get(declared), Some(UnitTypeKind::Nullable(payload))
            if types.get(*payload) == Some(&UnitTypeKind::Builtin(BuiltinType::Int)))
        && inputs
            .typed
            .expression_falls_through(UnitExpressionId::new(inputs.source_unit, initializer))
            == Some(true)
}

/// The ordinary name path must read an existing local value, not synthesize
/// storage from an unqualified spelling or unwrap a narrowed or borrowed slot.
/// The caller has already established the Copyable nullable/payload pairing.
fn copyable_local_nullable_slot(
    inputs: &RefineInputs<'_>,
    name: ExpressionId,
    left: ExpressionId,
    wrapper: UnitTypeId,
) -> bool {
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let Ok(node) = inputs.parsed.ast().expressions().get(name) else {
        return false;
    };
    let span = node.span();
    let Some(&symbol) = inputs.references.get(&(span.start(), span.end())) else {
        return false;
    };
    if !matches!(node.payload(), Expression::Name)
        || symbol.source_unit() != inputs.source_unit
        || inputs.typed.symbol_type(symbol) != Some(wrapper)
        || inputs.typed.expression_type(at(name)) != Some(wrapper)
        || inputs.typed.expression_category(at(name)) != Some(ExpressionCategory::Place)
        || inputs.typed.non_null_use(at(name)).is_some()
        || inputs.typed.expression_falls_through(at(left)) != Some(true)
        || inputs
            .owned
            .borrow_results()
            .bindings()
            .binary_search_by_key(&symbol, |binding| binding.binding())
            .is_ok()
    {
        return false;
    }
    inputs
        .names
        .names()
        .source_units()
        .get(symbol.source_unit().index())
        .and_then(|source| source.resolution().symbols().get(symbol.symbol().index()))
        .is_some_and(|symbol| {
            let declaration = symbol.span();
            symbol.kind() == SymbolKind::Variable
                && declaration.source_id() == inputs.span.source_id()
                && declaration.start() >= inputs.span.start()
                && declaration.end() <= span.start()
        })
}

pub(super) fn returning_call_operand(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
) -> Option<(ExpressionId, UnitTypeId, bool)> {
    let RefineBody::Block(body) = &inputs.body else {
        return None;
    };
    if inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || !inputs.parameters.is_empty()
        || !inputs.substitutions.is_empty()
    {
        return None;
    }
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let types = inputs.typed.types();
    let ast = inputs.parsed.ast();
    // Parentheses do not own the temporary. Frontend cleanup names the call
    // occurrence even when the condition's left operand has grouping nodes.
    let mut source = left;
    let operand = loop {
        let node = ast.expressions().get(source).ok()?;
        match node.payload() {
            Expression::Group { expression } => source = *expression,
            _ => break node,
        }
    };
    let fallback = ast.expressions().get(right).ok()?;
    let Expression::Call { arguments, .. } = operand.payload() else {
        return None;
    };
    if inputs.typed.expression_category(at(source)) != Some(ExpressionCategory::Temporary)
        || inputs.typed.expression_falls_through(at(source)) != Some(true)
        || inputs.typed.expression_falls_through(at(left)) != Some(true)
        || inputs.typed.expression_falls_through(at(right)) != Some(false)
    {
        return None;
    }
    let payload = inputs.typed.expression_type(at(expression))?;
    let nullable = inputs.typed.expression_type(at(source))?;
    let completed_return = if inputs.receiver.is_none() {
        // This first slice has no ambient branch/loop owner state: the Elvis
        // expression is the first immutable binding's direct initializer.
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let Statement::LocalVariable { declaration } =
            ast.statements().get(*elements.first()?).ok()?.payload()
        else {
            return None;
        };
        if !matches!(ast.items().get(*declaration).ok()?.payload(),
            Item::Variable { kind: VariableKind::Val, initializer, .. } if *initializer == expression)
        {
            return None;
        }
        let call = inputs.typed.call(at(source))?;
        matches!(fallback.payload(), Expression::Return { value: None, .. })
            && types.get(inputs.return_type) == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            && matches!(call.target(), UnitCallTarget::Declaration(_))
            && call.receiver().is_none()
            && call.arguments().is_empty()
            && call.instance().type_arguments().is_empty()
            && !call.aborts()
            && call.result_source() == CallableResultSource::Owned
            && call.return_type() == nullable
            && inputs.owned.call_may_dispatch(at(source)) == Some(true)
    } else {
        // Exchange commits before branching. Its nullable result belongs to
        // this expression, not the receiver field that now contains null.
        let [_, replacement] = arguments.as_slice() else {
            return None;
        };
        let Expression::Return {
            value: Some(value), ..
        } = fallback.payload()
        else {
            return None;
        };
        matches!(
            types.get(inputs.return_type),
            Some(UnitTypeKind::Nullable(_))
        ) && inputs.typed.copyability(inputs.return_type) == Copyability::Copyable
            && crate::ssa::lowering_support::is_null_literal(inputs.parsed, *value)
            && crate::ssa::lowering_support::is_null_literal(inputs.parsed, replacement.value)
            && inputs
                .receiver_field_replace(at(source), arguments)
                .is_some()
            && inputs.owned.field_replacement(at(source)).is_some()
    };
    if !completed_return
        || types.get(nullable) != Some(&UnitTypeKind::Nullable(payload))
        || inputs.typed.expression_type(at(left)) != Some(nullable)
        || inputs.typed.copyability(payload) != Copyability::MoveOnly
        || inputs.typed.is_resource_type(payload) != Some(false)
    {
        return None;
    }
    let UnitTypeKind::Nominal {
        declaration,
        arguments,
    } = types.get(payload)?
    else {
        return None;
    };
    if !arguments.is_empty()
        || inputs
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?
            .kind()
            != NominalKind::Class
    {
        return None;
    }
    let point = UnitDropPoint::ControlTransfer(at(right));
    #[cfg(test)]
    cleanup_work::probe();
    let facts = inputs.owned.drops();
    let (rows, fallback) = match inputs.drop_index {
        Some(index) => (index.emission_rows(point, facts), &[][..]),
        None => (&[][..], facts),
    };
    let mut drops = rows
        .iter()
        .filter_map(|&row| facts.get(row))
        .chain(fallback)
        .filter(|drop| {
            let matched = drop.point() == point;
            #[cfg(test)]
            cleanup_work::visit(matched);
            matched
        });
    let drop = drops.next();
    // The returning receiver-exchange case has no payload on this edge.
    // Body-local planning can elide cleanup of that null value, while SSA
    // must still retire the wrapper introduced by this exchange.
    let retire_empty = inputs.receiver.is_some() && drop.is_none();
    let explicit = drop.is_some_and(|drop| {
        drop.target() == UnitDropTarget::Temporary(at(source))
            && drop.value_origin() == operand.span()
            && !drop.is_conditional_temporary()
    });
    ((explicit || retire_empty)
        && drops.next().is_none()
        && inputs.owned.iteration_cleanup_at(point).is_none()
        && !inputs
            .owned
            .borrow_results()
            .ends()
            .iter()
            .any(|end| end.point() == point)
        && !inputs
            .owned
            .conditional_receiver_drops()
            .iter()
            .any(|drop| drop.point() == point))
    .then_some((source, payload, retire_empty))
}

/// A named owned nullable operand joins with a falling-through fallback of the same
/// MoveOnly, non-resource payload. The operand is either the function's only owned
/// parameter or an owned local `val`; the Elvis is a statement-level `val` initializer
/// or `return` value outside any loop or lambda (see `top_level_value`), so no loop or
/// pending loan state surrounds it. The existing
/// RHS planning must retire the wrapper on the null edge.
pub(super) fn named_owned_parameter_join(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
) -> Option<(UnitSymbolId, UnitTypeId)> {
    let RefineBody::Block(body) = inputs.body else {
        return None;
    };
    if inputs.receiver.is_some()
        || inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || !inputs.substitutions.is_empty()
        || inputs.constant_owned.is_some()
    {
        return None;
    }
    let ast = inputs.parsed.ast();
    let types = inputs.typed.types();
    let at = |id| UnitExpressionId::new(inputs.source_unit, id);
    if !top_level_value(inputs, body, expression) {
        return None;
    }
    let operand = ast.expressions().get(left).ok()?;
    if !matches!(operand.payload(), Expression::Name)
        || inputs.typed.non_null_use(at(left)).is_some()
        || inputs.typed.expression_falls_through(at(right)) != Some(true)
    {
        return None;
    }
    let span = operand.span();
    let symbol = *inputs.references.get(&(span.start(), span.end()))?;
    let payload = inputs.typed.expression_type(at(expression))?;
    let nullable = inputs.typed.expression_type(at(left))?;
    if types.get(nullable) != Some(&UnitTypeKind::Nullable(payload))
        || inputs.typed.expression_type(at(right)) != Some(payload)
    {
        return None;
    }
    let owned_parameter = || {
        let mut owned_parameters = inputs
            .parameters
            .iter()
            .zip(&inputs.modes)
            .filter_map(|(parameter, mode)| (*mode == ParameterMode::Value).then_some(*parameter));
        owned_parameters.next() == Some(symbol)
            && owned_parameters.next().is_none()
            && !inputs.modes.contains(&ParameterMode::Inout)
    };
    if !owned_parameter() && !owned_local_val(inputs, left, symbol, nullable) {
        return None;
    }
    if fallback_reads_other_nullable(inputs, right, Some(symbol))
        || !branch_exits_drop_only(inputs, expression, Some(symbol))
    {
        return None;
    }
    owned_join_payload(inputs, payload).then_some((symbol, payload))
}

/// SPEC-0921: an owned nullable call temporary joins with a falling-through fallback of
/// the same MoveOnly, non-resource payload. The call is a direct top-level declaration
/// call with scalar actuals; the Elvis is a statement-level `val` initializer or
/// `return` value outside any loop or lambda, or the whole expression body. The frontend hands the temporary to the Elvis
/// without planning any cleanup, so the null edge must retire the empty wrapper itself.
pub(super) fn owned_call_temporary_join(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
) -> Option<(ExpressionId, UnitTypeId)> {
    if inputs.receiver.is_some()
        || inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || !inputs.substitutions.is_empty()
        || inputs.constant_owned.is_some()
    {
        return None;
    }
    let ast = inputs.parsed.ast();
    let at = |id| UnitExpressionId::new(inputs.source_unit, id);
    let ungroup = |mut expr: ExpressionId| loop {
        match ast.expressions().get(expr).ok()?.payload() {
            Expression::Group { expression } => expr = *expression,
            _ => return Some(expr),
        }
    };
    let positioned = match inputs.body {
        RefineBody::Block(body) => top_level_value(inputs, body, expression),
        RefineBody::Expression(body) => ungroup(body) == Some(expression),
        RefineBody::Lambda(_) => false,
    };
    let source = ungroup(left)?;
    if !positioned
        || !matches!(
            ast.expressions().get(source).ok()?.payload(),
            Expression::Call { .. }
        )
        || inputs.typed.expression_falls_through(at(right)) != Some(true)
    {
        return None;
    }
    let payload = inputs.typed.expression_type(at(expression))?;
    let nullable = inputs.typed.expression_type(at(left))?;
    let call = inputs.typed.call(at(source))?;
    let unplanned = !inputs
        .owned
        .drops()
        .iter()
        .any(|drop| drop.target() == UnitDropTarget::Temporary(at(source)));
    (inputs.typed.types().get(nullable) == Some(&UnitTypeKind::Nullable(payload))
        && inputs.typed.expression_type(at(right)) == Some(payload)
        && inputs.typed.expression_category(at(source)) == Some(ExpressionCategory::Temporary)
        && inputs.typed.expression_falls_through(at(source)) == Some(true)
        && inputs.typed.expression_falls_through(at(left)) == Some(true)
        && matches!(call.target(), UnitCallTarget::Declaration(_))
        && call.receiver().is_none()
        && call.instance().type_arguments().is_empty()
        && !call.aborts()
        && call.result_source() == CallableResultSource::Owned
        && call.return_type() == nullable
        && inputs.owned.call_may_dispatch(at(source)) == Some(true)
        && (call.arguments().is_empty() || scalar_call_arguments(inputs, source))
        && unplanned
        && branch_exits_drop_only(inputs, expression, None)
        && !fallback_reads_other_nullable(inputs, right, None)
        && !fallback_reads_move_only(inputs, right)
        && owned_join_payload(inputs, payload))
    .then_some((source, payload))
}

/// SPEC-0922 review: the join requires each edge to leave the entry views unchanged.
/// When the Elvis sits on a path that later returns, the frontend may plan the drop of
/// another binding (for example a narrowed owned nullable local that other paths still
/// use) on the Elvis branch exits, which would end that binding's view on one edge.
/// Besides the operand's own retirement, only bindings that can never carry a view
/// (non-nullable String or plain class values) may be dropped there.
fn branch_exits_drop_only(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    operand: Option<UnitSymbolId>,
) -> bool {
    let control = UnitExpressionId::new(inputs.source_unit, expression);
    inputs.owned.drops().iter().all(|drop| match drop.point() {
        UnitDropPoint::BranchExit { control: at, .. } if at == control => {
            let UnitDropTarget::Named(dropped) = drop.target() else {
                return false;
            };
            operand == Some(dropped)
                || inputs
                    .typed
                    .symbol_type(dropped)
                    .is_some_and(|ty| owned_join_payload(inputs, ty))
        }
        _ => true,
    })
}

/// SPEC-0920/0922: the Elvis is a statement-level `val` initializer or `return` value
/// of the block body, reached only through nested `block { }` bodies and the branches
/// of statement-position `if`. Loop and lambda bodies are never entered, so no loop
/// or pending loan state surrounds it; a branch's narrowed views are left unchanged
/// by the join, which the builder checks on exit.
fn top_level_value(inputs: &RefineInputs<'_>, body: StatementId, expression: ExpressionId) -> bool {
    let ast = inputs.parsed.ast();
    let elements = match ast.statements().get(body).map(|node| node.payload()) {
        Ok(Statement::Block { elements } | Statement::ControlBody { elements }) => elements,
        _ => return false,
    };
    elements
        .iter()
        .any(|statement| statement_value(inputs, *statement, expression))
}

/// One statement of a searched body: a `val` initializer, a `return` value, a nested
/// `block { }`, or a statement-position `if` whose branches are searched in turn.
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
        Ok(Statement::LocalVariable { declaration }) => {
            ast.items().get(*declaration).is_ok_and(|item| {
                matches!(item.payload(),
                    Item::Variable { kind: VariableKind::Val, initializer, .. }
                        if *initializer == expression)
            })
        }
        Ok(Statement::Expression {
            expression: statement,
        }) => match ast.expressions().get(*statement).map(|node| node.payload()) {
            Ok(Expression::Return {
                value: Some(value), ..
            }) => *value == expression,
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

/// A fallback reading another nullable binding may end that binding's narrowed view
/// on the null edge only, leaving the two edges with different active views.
fn fallback_reads_other_nullable(
    inputs: &RefineInputs<'_>,
    right: ExpressionId,
    operand: Option<UnitSymbolId>,
) -> bool {
    let types = inputs.typed.types();
    let Ok(fallback) = inputs.parsed.ast().expressions().get(right) else {
        return true;
    };
    let fallback = fallback.span();
    inputs.references.iter().any(|(&(start, end), &read)| {
        start >= fallback.start()
            && end <= fallback.end()
            && Some(read) != operand
            && inputs
                .typed
                .symbol_type(read)
                .is_some_and(|ty| matches!(types.get(ty), Some(UnitTypeKind::Nullable(_))))
    })
}

/// SPEC-0921: the frontend plans no branch cleanup for a falling-through call-temporary
/// Elvis, so a fallback that moves, borrows or projects any MoveOnly binding cannot be
/// reconciled with the present edge.
fn fallback_reads_move_only(inputs: &RefineInputs<'_>, right: ExpressionId) -> bool {
    let Ok(fallback) = inputs.parsed.ast().expressions().get(right) else {
        return true;
    };
    let fallback = fallback.span();
    inputs.references.iter().any(|(&(start, end), &read)| {
        start >= fallback.start()
            && end <= fallback.end()
            && inputs
                .typed
                .symbol_type(read)
                .is_some_and(|ty| inputs.typed.copyability(ty) == Copyability::MoveOnly)
    })
}

/// The owned joins carry a MoveOnly, non-resource String or non-generic class payload.
fn owned_join_payload(inputs: &RefineInputs<'_>, payload: UnitTypeId) -> bool {
    if inputs.typed.copyability(payload) != Copyability::MoveOnly
        || inputs.typed.is_resource_type(payload) != Some(false)
    {
        return false;
    }
    match inputs.typed.types().get(payload) {
        Some(UnitTypeKind::Builtin(BuiltinType::String)) => true,
        Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) => {
            arguments.is_empty()
                && inputs
                    .typed
                    .signatures()
                    .declaration(*declaration)
                    .and_then(|signature| signature.nominal())
                    .is_some_and(|nominal| nominal.kind() == NominalKind::Class)
        }
        _ => false,
    }
}

/// An owned local `val` declared earlier in this function (not a parameter, not a
/// borrow-result binding) whose declared type is the operand's nullable type.
fn owned_local_val(
    inputs: &RefineInputs<'_>,
    name: ExpressionId,
    symbol: UnitSymbolId,
    nullable: UnitTypeId,
) -> bool {
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let Ok(node) = inputs.parsed.ast().expressions().get(name) else {
        return false;
    };
    if symbol.source_unit() != inputs.source_unit
        || inputs.parameters.contains(&symbol)
        || inputs.typed.symbol_type(symbol) != Some(nullable)
        || inputs.typed.expression_category(at(name)) != Some(ExpressionCategory::Place)
        || inputs
            .owned
            .borrow_results()
            .bindings()
            .binary_search_by_key(&symbol, |binding| binding.binding())
            .is_ok()
    {
        return false;
    }
    let span = node.span();
    inputs
        .names
        .names()
        .source_units()
        .get(symbol.source_unit().index())
        .and_then(|source| source.resolution().symbols().get(symbol.symbol().index()))
        .is_some_and(|declared| {
            let declaration = declared.span();
            declared.kind() == SymbolKind::Variable
                && declaration.source_id() == inputs.span.source_id()
                && declaration.start() >= inputs.span.start()
                && declaration.end() <= span.start()
        })
}
