//! Exact ordinary use of the post-clear nullable wrapper.
use super::*;
use lang_frontend::{
    name_resolution::{DeclarationId, UnitSymbolId},
    parser::StringPart,
    type_checking::UnitNullableWhenDescriptor,
};

pub(super) fn check(
    inputs: &RefineInputs<'_>,
    desc: &UnitNullableWhenDescriptor,
    observer: DeclarationId,
    root: UnitSymbolId,
    old_control: UnitExpressionId,
    guard: ExpressionId,
    print: ExpressionId,
) -> Option<()> {
    let index = inputs.drop_index?;
    let ast = inputs.parsed.ast();
    let id = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let expr = |expr| ast.expressions().get(expr).ok();
    let typed = inputs.typed;
    let Expression::If {
        condition,
        then_branch,
        else_branch: None,
        ..
    } = expr(guard)?.payload()
    else {
        return None;
    };
    let Statement::ControlBody { elements } = ast.statements().get(*then_branch).ok()?.payload()
    else {
        return None;
    };
    let [observation] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression {
        expression: observation,
    } = ast.statements().get(*observation).ok()?.payload()
    else {
        return None;
    };
    let Expression::Call {
        callee,
        arguments,
        type_arguments,
        ..
    } = expr(*observation)?.payload()
    else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    let call_id = id(*observation);
    let arg_id = id(argument.value);
    let call = typed.call(call_id)?;
    let [formal] = call.arguments() else {
        return None;
    };
    let site = inputs.source_plan.call_site(inputs.source_token, call_id)?;
    let dispatch = site.dispatch_key()?;
    if !matches!(expr(*callee)?.payload(), Expression::Name)
        || !matches!(expr(argument.value)?.payload(), Expression::Name)
        || argument.mode_marker.is_some()
        || argument.named_prefix.is_some()
        || !type_arguments.is_empty()
        || !call.instance().type_arguments().is_empty()
        || call.target() != UnitCallTarget::Declaration(observer)
        || call.receiver().is_some()
        || call.aborts()
        || call.result_source() != CallableResultSource::Owned
        || typed.types().get(call.return_type()) != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        || formal.mode() != ParameterMode::Borrow
        || formal.crosses_thread()
        || formal.argument_index() != 0
        || formal.parameter_index() != 0
        || formal.parameter_type() != desc.inner_type()
        || !site.delegation().is_empty()
        || dispatch.target() != UnitCallableTarget::Declaration(observer)
        || !inputs.function_ids.contains_key(dispatch)
    {
        return None;
    }
    // The condition is evaluated once by the ordinary builder, which also
    // peels Group. Look up the typed comparison at that same inner node only.
    let comparison = crate::ssa::borrow_result_support::ungroup(
        inputs.parsed,
        *condition,
        expr(*condition)?.span(),
    )
    .ok()?;
    if comparison != *condition {
        let outer = id(*condition);
        let inner = id(comparison);
        let boolean = typed.expression_type(inner)?;
        if typed.types().get(boolean) != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
            || typed.expression_type(outer) != Some(boolean)
            || typed.expression_falls_through(inner) != Some(true)
            || typed.expression_falls_through(outer) != Some(true)
        {
            return None;
        }
    }
    let compare = index.fresh_null_comparison(id(comparison), typed.null_comparisons())?;
    let narrowed = index.fresh_non_null_use(arg_id, typed.non_null_uses())?;
    if id(guard) == old_control
        || compare.symbol() != root
        || !compare.non_null_when_true()
        || compare.nullable_type() != desc.nullable_type()
        || narrowed.symbol() != root
        || narrowed.declared_type() != desc.nullable_type()
        || narrowed.narrowed_type() != desc.inner_type()
    {
        return None;
    }

    // This fact is a different source-qualified operand and a real normal
    // end; the old plan has exactly one different observer. No lexical/typed
    // generation is invented: the two adjacent source statements have no write
    // between the checked clear and this exact new control.
    let point = UnitDropPoint::CallReturn(call_id);
    let facts = inputs.owned.direct_call_loan_ends();
    let [end] = index.direct_call_end_rows(point, facts) else {
        return None;
    };
    let loan = facts.get(*end)?.loan();
    if loan.call() != call_id
        || loan.argument() != arg_id
        || loan.kind() != SourceLoanKind::Shared
        || !matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == root)
    {
        return None;
    }

    let Expression::Call {
        arguments,
        type_arguments,
        ..
    } = expr(print)?.payload()
    else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    let Expression::String { parts } = expr(argument.value)?.payload() else {
        return None;
    };
    if argument.mode_marker.is_some()
        || argument.named_prefix.is_some()
        || !type_arguments.is_empty()
        || !parts.iter().all(|part| matches!(part, StringPart::Text(_)))
        || !typed.call(id(print))?.prints_line()
    {
        return None;
    }
    Some(())
}
