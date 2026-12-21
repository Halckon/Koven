//! Shared admission receipts for the supported Elvis shapes.
#[cfg(test)]
mod cleanup_work;
mod position;
use super::{RefineBody, RefineInputs};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::{BinaryOperator, Expression, Item, LiteralKind, Statement, StringPart, VariableKind},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ExpressionCategory, NominalKind,
        ParameterMode, UnitAggregateProjectionKind, UnitCallTarget, UnitExpressionId, UnitTypeId,
        UnitTypeKind,
    },
};
use position::{
    copyable_construction_fallback, copyable_diverging_elvis, is_safe_call_temporary,
    top_level_value,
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

/// Copyable 可空操作数配合发散右侧（`return` / `break` / `continue` / `error(...)`）。
pub(super) fn returning_scalar_parameter(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
) -> Option<UnitTypeId> {
    copyable_diverging_elvis(inputs, expression, left, right)
}

/// A Copyable join using an existing nullable representation and a checked fallback:
/// a parameter, a local slot, a field, a lookup, or a completed nullable call.
pub(super) fn copyable_value_join(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    left: ExpressionId,
    right: ExpressionId,
    has_initialized_local: impl FnOnce(UnitSymbolId) -> bool,
) -> Option<UnitTypeId> {
    let ast = inputs.parsed.ast();
    let at = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let ungroup =
        |expr| crate::ssa::borrow_result_support::ungroup(inputs.parsed, expr, inputs.span).ok();
    let signed_literal_kind =
        |expr| ungroup(expr).and_then(|root| position::signed_literal(inputs, root));
    let signed_integer_literal =
        |expr| matches!(signed_literal_kind(expr), Some(LiteralKind::Integer(_)));
    let signed_float_literal =
        |expr| matches!(signed_literal_kind(expr), Some(LiteralKind::Float(_)));
    let is_scalar = |kind: &UnitTypeKind| {
        matches!(kind, UnitTypeKind::Builtin(builtin)
            if matches!(builtin, BuiltinType::Boolean | BuiltinType::Char)
                || crate::ssa::lowering_support::is_integer_builtin(*builtin)
                || crate::ssa::lowering_support::is_float_builtin(*builtin))
    };
    let payload = inputs.concrete(inputs.typed.expression_type(at(expression))?)?;
    let wrapper = inputs.concrete(inputs.typed.expression_type(at(left))?)?;
    let types = inputs.typed.types();
    let kind = types.get(payload)?;
    let scalar = is_scalar(kind);
    let integer = |ty| {
        matches!(types.get(ty), Some(UnitTypeKind::Builtin(builtin))
            if crate::ssa::lowering_support::is_integer_builtin(*builtin))
    };
    let float = |ty| {
        matches!(types.get(ty), Some(UnitTypeKind::Builtin(builtin))
            if crate::ssa::lowering_support::is_float_builtin(*builtin))
    };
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
    let indexed_lookup = inputs.typed.container_get_or_null(at(source));
    let mut local_slot = false;
    let field_projection = lookup_payload_supported()
        && inputs
            .typed
            .aggregate_projection(at(source))
            .is_some_and(|projection| {
                projection.kind() == UnitAggregateProjectionKind::Field
                    && inputs.concrete(projection.ty()) == Some(wrapper)
                    && inputs.typed.expression_falls_through(at(left)) == Some(true)
            });
    // The validated operation fixes the receiver and target types, including
    // float-to-integer and Int-to-Char conversions. Reuse its nullable result.
    let nullable_operation = scalar
        && inputs
            .typed
            .integer_operation(at(source))
            .is_some_and(|op| {
                op.expression() == at(source)
                    && op.kind().has_nullable_result()
                    && inputs.concrete(op.result_type()) == Some(wrapper)
            });
    if nullable_operation && !inputs.typed.expression_falls_through(at(left))? {
        // An operand may return before the operation can produce a nullable value.
        return Some(payload);
    }
    let call_temporary = lookup_payload_supported()
        && (copyable_call_temporary(inputs, source, left, wrapper, true)
            || nullable_operation
            || is_safe_call_temporary(inputs, source, left, wrapper)
            // SPEC-0931：`?.` 的结果同样是一次求值的自有 Copyable 可空值。
            || inputs
                .typed
                .safe_member(at(source))
                .is_some_and(|fact| inputs.concrete(fact.result_type()) == Some(wrapper)));
    if call_temporary || field_projection {
        // SPEC-0921 / N03：左侧调用临时值或可空 Copyable 字段投影已由普通表达式
        // lowering 求值一次，结果是自有的 Copyable 可空值，汇合不需要额外清理。
    } else if let Some(lookup) = indexed_lookup {
        if !lookup_payload_supported()
            || lookup.expression() != at(source)
            || inputs.concrete(lookup.result_type()) != Some(wrapper)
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
            || inputs.concrete(lookup.value_type()) != Some(payload)
            || inputs.concrete(lookup.result_type()) != Some(wrapper)
            || inputs.typed.expression_falls_through(at(left)) != Some(true)
        {
            return None;
        }
    } else {
        let inline_payload = scalar
            || matches!(kind, UnitTypeKind::Nominal { declaration, .. }
            if inputs.typed.signatures().declaration(*declaration)
                .and_then(|signature| signature.nominal())
                .is_some_and(|nominal| matches!(
                    nominal.kind(),
                    NominalKind::ValueClass | NominalKind::EnumClass
                )));
        if !inline_payload {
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
                    && inputs.concrete(inputs.typed.expression_type(at(right))?) == Some(payload)
                    && inputs.typed.expression_falls_through(at(right)) == Some(true)
                    && signed_integer_literal(right))
                .then_some(payload);
            }
            // Only follow the returned value's Elvis chain, never a nested
            // argument, initializer or arithmetic operand.
            let mut tail = ungroup(position::direct_return_value(inputs)?)?;
            while tail != expression {
                let Expression::Binary {
                    operator: BinaryOperator::Elvis,
                    right,
                    ..
                } = ast.expressions().get(tail).ok()?.payload()
                else {
                    return None;
                };
                tail = ungroup(*right)?;
            }
            if inputs.return_type != payload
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
    if inputs.concrete(inputs.typed.expression_type(at(right))?) != Some(payload)
        || inputs.typed.expression_falls_through(at(right)) != Some(true)
    {
        return None;
    }
    // The fallback cannot move or rebind any of the caller's locals.
    let scalar_fallback = map_lookup.is_some()
        || (indexed_lookup.is_some() && scalar)
        || local_slot
        || call_temporary
        || field_projection;
    let source = ungroup(right)?;
    match ast.expressions().get(source).ok()?.payload() {
        Expression::Literal(_) | Expression::Name => Some(payload),
        // Both callers check the inner join recursively. Its left side now runs
        // conditionally too, so it must leave the caller's storage untouched.
        Expression::Binary {
            left,
            operator: BinaryOperator::Elvis,
            right,
            ..
        } if scalar
            && inputs.typed.expression_falls_through(at(*left)) == Some(true)
            && inputs.typed.expression_falls_through(at(*right)) == Some(true)
            && position::nested_scalar_source(inputs, ungroup(*left)?) =>
        {
            Some(payload)
        }
        Expression::Prefix { .. }
            if (scalar_fallback || scalar)
                && ((integer(payload) && signed_integer_literal(source))
                    || (float(payload) && signed_float_literal(source))) =>
        {
            Some(payload)
        }
        Expression::Member { .. } if copyable_construction_fallback(inputs, source, payload) => {
            Some(payload)
        }
        Expression::Call { arguments, .. } => {
            if copyable_construction_fallback(inputs, source, payload) {
                return Some(payload);
            }
            if scalar
                && inputs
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
                            && inputs.concrete(op.result_type()) == Some(payload)
                            && simple_operand(op.receiver())
                            && op.argument().is_none_or(simple_operand)
                    })
            {
                return Some(payload);
            }
            let call = inputs.typed.call(at(source))?;
            // This lazy edge may evaluate pure scalar reads but cannot mutate
            // caller storage or introduce a move-only argument retirement.
            let scalar_arguments = scalar_fallback && scalar_call_arguments(inputs, source);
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
                && inputs.concrete(call.return_type()) == Some(payload)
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
                let Some(ty) = inputs.concrete(argument.parameter_type()) else {
                    return false;
                };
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
                    && inputs
                        .typed
                        .expression_type(expression)
                        .and_then(|actual_ty| inputs.concrete(actual_ty))
                        == Some(ty)
                    && inputs.typed.expression_falls_through(expression) == Some(true)
                    && inputs.owned.call_argument_completed(expression)
                    && simple_read(actual.value)
            })
}

/// A direct call with a Copyable result. Only an unconditional operand can
/// borrow a class root whose last use might retire it in the caller.
fn copyable_call_temporary(
    inputs: &RefineInputs<'_>,
    source: ExpressionId,
    left: ExpressionId,
    result: UnitTypeId,
    allow_shared_class: bool,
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
        && call.return_type() == result
        && inputs.owned.call_may_dispatch(at(source)) == Some(true)
        && (call.arguments().is_empty()
            || scalar_call_arguments(inputs, source)
            || (allow_shared_class && position::shared_class_argument(inputs, source).is_some()))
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
    returning_call_operand_strict(inputs, expression, left, right)
        .or_else(|| position::owned_diverging_call_elvis(inputs, expression, left, right))
}

fn returning_call_operand_strict(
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
    if !branch_exits_balanced(inputs, expression, right, Some(symbol)) {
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
    if inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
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
        RefineBody::Expression(body) => {
            ungroup(body) == Some(expression) || position::call_argument(inputs, body, expression)
        }
        RefineBody::Lambda(_) => false,
    };
    let source = ungroup(left)?;
    if !positioned
        || !matches!(
            ast.expressions().get(source).ok()?.payload(),
            Expression::Call { .. } | Expression::Member { safe: true, .. }
        )
        || inputs.typed.expression_falls_through(at(right)) != Some(true)
    {
        return None;
    }
    let payload = inputs.concrete(inputs.typed.expression_type(at(expression))?)?;
    let nullable = inputs.concrete(inputs.typed.expression_type(at(left))?)?;
    let call = inputs.typed.call(at(source))?;
    let unplanned = !inputs
        .owned
        .drops()
        .iter()
        .any(|drop| drop.target() == UnitDropTarget::Temporary(at(source)));
    let ordinary_call = matches!(call.target(), UnitCallTarget::Declaration(_))
        && call.receiver().is_none()
        && call.instance().type_arguments().is_empty()
        && !call.aborts()
        && call.result_source() == CallableResultSource::Owned
        && inputs.concrete(call.return_type()) == Some(nullable)
        && inputs.owned.call_may_dispatch(at(source)) == Some(true)
        && (call.arguments().is_empty() || scalar_call_arguments(inputs, source));
    let safe_call = is_safe_call_temporary(inputs, source, left, nullable);
    (inputs.typed.types().get(nullable) == Some(&UnitTypeKind::Nullable(payload))
        && inputs
            .typed
            .expression_type(at(right))
            .and_then(|ty| inputs.concrete(ty))
            == Some(payload)
        && inputs.typed.expression_category(at(source)) == Some(ExpressionCategory::Temporary)
        && inputs.typed.expression_falls_through(at(source)) == Some(true)
        && inputs.typed.expression_falls_through(at(left)) == Some(true)
        && (ordinary_call || safe_call)
        && unplanned
        && branch_exits_balanced(inputs, expression, right, None)
        && !fallback_moves_place(inputs, right)
        && owned_join_payload(inputs, payload))
    .then_some((source, payload))
}

/// SPEC-0922/0964: the builder requires both edges to reach the join with the same
/// active views. A binding dropped on one Elvis branch exit must therefore end on the
/// other edge too: on the other branch exit, or (for the present edge) at its last use
/// inside the fallback. Only the operand's own retirement and bindings that can never
/// carry a view (non-nullable String or plain class values) are exempt. Any other drop
/// target on these exits is refused.
fn branch_exits_balanced(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    right: ExpressionId,
    operand: Option<UnitSymbolId>,
) -> bool {
    let control = UnitExpressionId::new(inputs.source_unit, expression);
    let mut exits = [Vec::new(), Vec::new()];
    for drop in inputs.owned.drops() {
        if let UnitDropPoint::BranchExit {
            control: at,
            branch,
        } = drop.point()
            && at == control
        {
            let (UnitDropTarget::Named(dropped), Some(edge)) =
                (drop.target(), exits.get_mut(branch))
            else {
                return false;
            };
            edge.push(dropped);
        }
    }
    let Ok(fallback) = inputs.parsed.ast().expressions().get(right) else {
        return false;
    };
    let fallback = fallback.span();
    let read_in_fallback = |symbol: UnitSymbolId| {
        inputs.references.iter().any(|(&(start, end), &read)| {
            read == symbol && start >= fallback.start() && end <= fallback.end()
        })
    };
    let viewless = |symbol: UnitSymbolId| {
        inputs
            .typed
            .symbol_type(symbol)
            .is_some_and(|ty| owned_join_payload(inputs, ty))
    };
    let [present, absent] = &exits;
    present
        .iter()
        .all(|&dropped| absent.contains(&dropped) || read_in_fallback(dropped) || viewless(dropped))
        && absent.iter().all(|&dropped| {
            operand == Some(dropped) || present.contains(&dropped) || viewless(dropped)
        })
}

/// SPEC-0921/0964: the frontend plans an unselected Elvis fallback as a read, so a
/// fallback that is itself a MoveOnly place (`s() ?: loc`) would deliver a binding the
/// planner still owns. Calls, operators and projections inside the fallback produce
/// fresh values and are planned normally.
fn fallback_moves_place(inputs: &RefineInputs<'_>, mut right: ExpressionId) -> bool {
    let ast = inputs.parsed.ast();
    while let Ok(Expression::Group { expression }) =
        ast.expressions().get(right).map(|node| node.payload())
    {
        right = *expression;
    }
    let at = UnitExpressionId::new(inputs.source_unit, right);
    inputs.typed.expression_category(at) != Some(ExpressionCategory::Temporary)
        || inputs
            .typed
            .expression_type(at)
            .is_none_or(|ty| inputs.typed.copyability(ty) != Copyability::MoveOnly)
}

/// The owned joins carry a MoveOnly, non-resource String or concrete class payload.
fn owned_join_payload(inputs: &RefineInputs<'_>, payload: UnitTypeId) -> bool {
    if inputs.typed.copyability(payload) != Copyability::MoveOnly
        || inputs.typed.is_resource_type(payload) != Some(false)
    {
        return false;
    }
    match inputs.typed.types().get(payload) {
        Some(UnitTypeKind::Builtin(BuiltinType::String)) => true,
        Some(UnitTypeKind::Nominal { declaration, .. }) => inputs
            .typed
            .signatures()
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
            .is_some_and(|nominal| nominal.kind() == NominalKind::Class),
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
