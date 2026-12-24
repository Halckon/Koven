//! Exact ordinary use of the post-clear nullable wrapper.
use super::*;
use crate::ssa::lowering_support::callable_instances::SourceToken;
use lang_frontend::{
    name_resolution::{DeclarationId, UnitSymbolId},
    parser::{FunctionBody, FunctionForm, Item, StringPart},
    type_checking::UnitNullableWhenDescriptor,
};
use std::collections::BTreeMap;

pub(super) fn check(
    inputs: &RefineInputs<'_>,
    desc: &UnitNullableWhenDescriptor,
    observer: DeclarationId,
    root: UnitSymbolId,
    old_control: UnitExpressionId,
    tail: &FreshClearTail,
) -> Option<()> {
    let index = inputs.drop_index?;
    let ast = inputs.parsed.ast();
    let id = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let expr = |expr| ast.expressions().get(expr).ok();
    let typed = inputs.typed;
    let guard = tail.guard;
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
    // generation is invented: any intervening source statements are checked
    // below as independent intrinsics with no access to the replacement.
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

    let mut bodies = StaticOutputBodies::default();
    for &(statement, effect) in &tail.prefix {
        if static_output(inputs, effect, Some(statement)).is_none() {
            closed_static_output_call(
                inputs,
                effect,
                statement,
                inputs.source_token,
                None,
                1,
                &mut bodies,
            )?;
        }
    }
    for &effect in &tail.suffix {
        static_output(inputs, effect, None)?;
    }
    Some(())
}

// Valid only during one check, where parsed/typed/owned facts, source plan,
// and function-id map are immutable. The frozen source token identifies the
// concrete callee; the declaration and remaining allowance are also explicit.
// Neither a caller's call site nor its cleanup evidence is cached here.
#[derive(Default)]
struct StaticOutputBodies {
    checked: BTreeMap<(SourceToken, DeclarationId, u8), bool>,
    #[cfg(test)]
    work: work::Counts,
}

#[cfg(test)]
impl Drop for StaticOutputBodies {
    fn drop(&mut self) {
        work::record(self.work);
    }
}

#[cfg(test)]
#[path = "fresh_guard/work.rs"]
mod work;

/// A nullary local procedure can retain its real direct dispatch if every
/// statement in its resolved definition is certified by the same closed
/// static-output rule. This is a body proof, not an inferred effect from
/// the name, the Unit result, or the absence of arguments. At most one
/// additional resolved local call level may be inspected; deeper or cyclic
/// calls cannot discharge the bounded proof.
fn closed_static_output_call(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    statement: UnitStatementId,
    caller: SourceToken,
    caller_declaration: Option<DeclarationId>,
    remaining_nested_calls: u8,
    bodies: &mut StaticOutputBodies,
) -> Option<()> {
    let ast = inputs.parsed.ast();
    let id = UnitExpressionId::new(inputs.source_unit, expression);
    let Expression::Call {
        callee,
        arguments,
        type_arguments,
        ..
    } = ast.expressions().get(expression).ok()?.payload()
    else {
        return None;
    };
    let typed = inputs.typed;
    let call = typed.call(id)?;
    let UnitCallTarget::Declaration(target) = call.target() else {
        return None;
    };
    let site = inputs.source_plan.call_site(caller, id)?;
    let key = site.dispatch_key()?;
    if !matches!(
        ast.expressions().get(*callee).ok()?.payload(),
        Expression::Name
    ) || !arguments.is_empty()
        || !type_arguments.is_empty()
        || !call.arguments().is_empty()
        || !call.instance().type_arguments().is_empty()
        || call.receiver().is_some()
        || call.aborts()
        || call.result_source() != CallableResultSource::Owned
        || typed.types().get(call.return_type()) != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        || typed.expression_falls_through(id) != Some(true)
        || inputs.owned.call_may_dispatch(id) != Some(true)
        || !site.delegation().is_empty()
        || key.is_specialized()
        || key.target() != UnitCallableTarget::Declaration(target)
        || !inputs.function_ids.contains_key(key)
    {
        return None;
    }
    // The body belongs to the frozen dispatch source, not to the source
    // instance that requested this proof. For a lexical nested call also
    // authenticate the enclosing declaration; neither lookup creates a route.
    let callee_source = match caller_declaration {
        Some(owner) => inputs
            .source_plan
            .checked_registered_direct_source(owner, caller, id, target)?,
        None => inputs.source_plan.registered_direct_source(caller, id)?,
    };
    if inputs.source_plan.source(callee_source) != Some(key) {
        return None;
    }
    let declared = inputs
        .names
        .names()
        .index()
        .declarations()
        .get(target.index())?;
    if declared.id() != target || declared.source_unit() != inputs.source_unit {
        return None;
    }
    let index = inputs.drop_index?;
    let loans = inputs.owned.loans();
    let ends = inputs.owned.direct_call_loan_ends();
    if index.call_loan_count(id, loans) != 0 || index.direct_call_end_count(id, ends) != 0 {
        return None;
    }
    [
        UnitDropPoint::CallReturn(id),
        UnitDropPoint::AfterExpression(id),
        UnitDropPoint::AfterStatement(statement),
    ]
    .into_iter()
    .all(|point| {
        index.emission_rows(point, inputs.owned.drops()).is_empty()
            && index.direct_call_end_rows(point, ends).is_empty()
    })
    .then_some(())?;
    #[cfg(test)]
    {
        bodies.work.sites += 1;
    }
    let cache_key = (callee_source, target, remaining_nested_calls);
    if let Some(&admissible) = bodies.checked.get(&cache_key) {
        return admissible.then_some(());
    }
    #[cfg(test)]
    {
        bodies.work.bodies += 1;
    }
    // Every nested inspection decreases depth. No provisional success is
    // inserted, so recursive calls cannot discharge the bounded proof.
    let admissible = closed_static_output_body(
        inputs,
        declared.root(),
        callee_source,
        target,
        remaining_nested_calls,
        bodies,
    )
    .is_some();
    bodies.checked.insert(cache_key, admissible);
    admissible.then_some(())
}

fn closed_static_output_body(
    inputs: &RefineInputs<'_>,
    item: lang_frontend::ast::ItemId,
    callee_source: SourceToken,
    target: DeclarationId,
    remaining_nested_calls: u8,
    bodies: &mut StaticOutputBodies,
) -> Option<()> {
    let ast = inputs.parsed.ast();
    let Item::Function {
        extension_receiver: None,
        parameters,
        type_parameters,
        form:
            FunctionForm::ImplicitUnitBlock(body)
            | FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                ..
            },
        ..
    } = ast.items().get(item).ok()?.payload()
    else {
        return None;
    };
    if !parameters.is_empty() || !type_parameters.is_empty() {
        return None;
    }
    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    if elements.is_empty() {
        return None;
    }
    for &local in elements {
        #[cfg(test)]
        {
            bodies.work.statements += 1;
        }
        let Statement::Expression { expression } = ast.statements().get(local).ok()?.payload()
        else {
            return None;
        };
        let local = UnitStatementId::new(inputs.source_unit, local);
        if static_output(inputs, *expression, Some(local)).is_none() {
            closed_static_output_call(
                inputs,
                *expression,
                local,
                callee_source,
                Some(target),
                remaining_nested_calls.checked_sub(1)?,
                bodies,
            )?;
        }
    }
    Some(())
}

/// The fundamental independently certified effect is this typed intrinsic. Its
/// sole operand contains no references or interpolation, and before the
/// fresh guard any lowering facts may concern only its own literal.
pub(in crate::ssa::refine) fn static_output(
    inputs: &RefineInputs<'_>,
    effect: ExpressionId,
    before_guard: Option<UnitStatementId>,
) -> Option<()> {
    let ast = inputs.parsed.ast();
    let id = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let Expression::Call {
        arguments,
        type_arguments,
        ..
    } = ast.expressions().get(effect).ok()?.payload()
    else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    let Expression::String { parts } = ast.expressions().get(argument.value).ok()?.payload() else {
        return None;
    };
    let call = inputs.typed.call(id(effect))?;
    if argument.mode_marker.is_some()
        || argument.named_prefix.is_some()
        || !type_arguments.is_empty()
        || !parts.iter().all(|part| matches!(part, StringPart::Text(_)))
        || !call.prints_line()
    {
        return None;
    }
    if let Some(statement) = before_guard {
        let literal = id(argument.value);
        let effect = id(effect);
        if call.receiver().is_some()
            || call.aborts()
            || call.result_source() != CallableResultSource::Owned
            || inputs.typed.types().get(call.return_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || inputs.typed.expression_falls_through(effect) != Some(true)
            || inputs.typed.expression_falls_through(literal) != Some(true)
        {
            return None;
        }
        let index = inputs.drop_index?;
        let drops = inputs.owned.drops();
        let ends = inputs.owned.direct_call_loan_ends();
        for point in [
            UnitDropPoint::AfterExpression(literal),
            UnitDropPoint::CallReturn(effect),
            UnitDropPoint::AfterExpression(effect),
            UnitDropPoint::AfterStatement(statement),
        ] {
            for &row in index.emission_rows(point, drops) {
                if drops.get(row)?.target() != UnitDropTarget::Temporary(literal) {
                    return None;
                }
            }
            for &row in index.direct_call_end_rows(point, ends) {
                let loan = ends.get(row)?.loan();
                if loan.kind() != SourceLoanKind::Shared
                    || loan.call() != effect
                    || loan.argument() != literal
                    || loan.target() != &UnitLoanTarget::Temporary(literal)
                {
                    return None;
                }
            }
        }
    }
    Some(())
}
