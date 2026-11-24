//! A local callable may change layout only when no CFG edge transports both owners.
use super::{RefineBody, RefineInputs};
use crate::ssa::{borrow_result_support::ungroup, model::SsaTypeId};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::UnitSymbolId,
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, UnitDropPoint, UnitDropTarget,
        UnitIterationExitKind,
    },
    parser::{Expression, Item, NameMarker, Statement, VariableKind},
    type_checking::{
        IterationProvider, UnitCallTarget, UnitExpressionId, UnitSequentialIterationBinding,
        UnitStatementId,
    },
};

/// For the exact one-shot provider loop, the thin initializer is gone before the
/// header and the new owner is gone at its sole call before the break. Neither
/// owner reaches the exhaustion/break join. Return the separate physical types.
pub(super) fn one_shot(
    inputs: &RefineInputs<'_>,
    assignment: ExpressionId,
    target: ExpressionId,
    rhs: ExpressionId,
    symbol: UnitSymbolId,
) -> Option<(SsaTypeId, SsaTypeId)> {
    let RefineBody::Block(root) = inputs.body else {
        return None;
    };
    let ast = inputs.parsed.ast();
    let statements = ast.statements();
    let expressions = ast.expressions();
    let expr_id = |expr| UnitExpressionId::new(inputs.source_unit, expr);
    let stmt_id = |stmt| UnitStatementId::new(inputs.source_unit, stmt);
    let span_key = |expr| {
        let span = expressions.get(expr).ok()?.span();
        Some((span.start(), span.end()))
    };
    let scoped_body = statements.get(root).ok()?;
    let scope = scoped_body.span();
    let Statement::Block { elements } = scoped_body.payload() else {
        return None;
    };
    let [declaration, loop_statement] = elements.as_slice() else {
        return None;
    };
    let variable = |statement: StatementId| match statements.get(statement).ok()?.payload() {
        Statement::LocalVariable { declaration } => {
            match ast.items().get(*declaration).ok()?.payload() {
                Item::Variable {
                    kind,
                    name: NameMarker::Present(name),
                    initializer,
                    ..
                } => Some((*kind, *name, *initializer)),
                _ => None,
            }
        }
        _ => None,
    };
    let (VariableKind::Var, name, initial_value) = variable(*declaration)? else {
        return None;
    };
    let source = inputs
        .names
        .names()
        .source_units()
        .get(symbol.source_unit().index())?;
    if symbol.source_unit() != inputs.source_unit
        || source
            .resolution()
            .symbols()
            .get(symbol.symbol().index())?
            .span()
            != name
    {
        return None;
    }
    let plan = inputs.owned.iteration(stmt_id(*loop_statement))?;
    let descriptor = plan.descriptor();
    let UnitSequentialIterationBinding::Name(element) = descriptor.binding() else {
        return None;
    };
    if !matches!(descriptor.provider(), IterationProvider::Sequential(_)) {
        return None;
    }
    let Statement::For { body, .. } = statements.get(*loop_statement).ok()?.payload() else {
        return None;
    };
    let (Statement::Block { elements } | Statement::ControlBody { elements }) =
        statements.get(*body).ok()?.payload()
    else {
        return None;
    };
    let [inner, set, use_call, end] = elements.as_slice() else {
        return None;
    };
    let (_, inner_name, inner_value) = variable(*inner)?;
    let (_, _, call) = variable(*use_call)?;
    let expression = |statement| match statements.get(statement).ok()?.payload() {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let break_expr = expression(*end)?;
    if expression(*set)? != assignment
        || !matches!(
            expressions.get(break_expr).ok()?.payload(),
            Expression::Break { .. }
        )
    {
        return None;
    }
    let Expression::Call {
        callee, arguments, ..
    } = expressions.get(call).ok()?.payload()
    else {
        return None;
    };
    let callee = span_key(*callee)?;
    let target = span_key(target)?;
    let call_descriptor = inputs.typed.call(expr_id(call))?;
    if !arguments.is_empty()
        || call_descriptor.target() != UnitCallTarget::FunctionValue
        || call_descriptor.aborts()
        || inputs.references.get(&callee) != Some(&symbol)
        || inputs.references.get(&target) != Some(&symbol)
        || inputs
            .references
            .range((scope.start(), 0)..(scope.end(), 0))
            .any(|(site, referred)| *referred == symbol && *site != callee && *site != target)
    {
        return None;
    }

    let planned_literal = |value| {
        let root = ungroup(inputs.parsed, value, inputs.span).ok()?;
        inputs.callables.get(&expr_id(root))
    };
    let initial = planned_literal(initial_value)?;
    let inner = planned_literal(inner_value)?;
    let replacement = planned_literal(rhs)?;
    let ([shared], [captured]) = (inner.captures.as_slice(), replacement.captures.as_slice())
    else {
        return None;
    };
    if !initial.captures.is_empty()
        || initial.callable == replacement.callable
        || shared.symbol != *element
        || shared.mode != ClosureCaptureMode::Shared
        || shared.effect != ClosureCaptureEffect::Borrow
        || !captured.checked_callable_layout
        || captured.ty != inner.callable
        || captured.mode != ClosureCaptureMode::Owned
        || captured.effect != ClosureCaptureEffect::Move
        || captured.symbol.source_unit() != inputs.source_unit
        || source
            .resolution()
            .symbols()
            .get(captured.symbol.symbol().index())?
            .span()
            != inner_name
    {
        return None;
    }
    let mut exits = plan.exits().iter().map(|exit| exit.kind());
    let first = exits.next()?;
    let second = exits.next()?;
    if exits.next().is_some()
        || !matches!((first, second),
            (UnitIterationExitKind::Break(id), UnitIterationExitKind::Exhaustion)
            | (UnitIterationExitKind::Exhaustion, UnitIterationExitKind::Break(id))
                if id == expr_id(break_expr))
    {
        return None;
    }

    // One exact physical source for this route. Reuse the existing lazy
    // ordinal index instead of scanning all Unit drops for each function.
    let facts = inputs.owned.drops();
    let ordinals =
        inputs
            .subset_drop_index?
            .candidates(inputs.names, inputs.source_unit, scope, facts)?;
    let mut drops = ordinals
        .into_iter()
        .map(|ordinal| &facts[ordinal])
        .filter(|fact| fact.target() == UnitDropTarget::Named(symbol));
    let initial_drop = drops.next()?;
    let replacement_drop = drops.next()?;
    if drops.next().is_some()
        || initial_drop.point() != UnitDropPoint::AfterStatement(stmt_id(*declaration))
        || initial_drop.value_origin() != name
        || initial_drop.is_conditional_temporary()
        || replacement_drop.point() != UnitDropPoint::CallReturn(expr_id(call))
        || replacement_drop.value_origin() != expressions.get(assignment).ok()?.span()
        || replacement_drop.is_conditional_temporary()
    {
        return None;
    }
    Some((initial.callable, replacement.callable))
}
