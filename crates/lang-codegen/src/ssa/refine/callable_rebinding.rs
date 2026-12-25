//! A local callable may change layout only when no CFG edge transports both owners.
use super::{RefineBody, RefineInputs};
use crate::ssa::{borrow_result_support::ungroup, model::SsaTypeId};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::UnitSymbolId,
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, UnitDropPoint, UnitDropTarget,
        UnitIterationCleanupAction, UnitIterationExitKind, UnitIterationSourceAccess,
        UnitLoanTarget,
    },
    parser::{Expression, Item, NameMarker, Statement, VariableKind},
    type_checking::{
        IntrinsicTypeConstructor, IterationProvider, ParameterMode, SequentialContainerKind,
        UnitCallTarget, UnitExpressionId, UnitSequentialIterationBinding, UnitStatementId,
        UnitTypeKind,
    },
};

mod map_local;

/// Both eligible routes retire the prior concrete owner before forming a
/// separately typed local slot. No physical layout is reinterpreted.
pub(super) fn one_shot(
    inputs: &RefineInputs<'_>,
    assignment: ExpressionId,
    target: ExpressionId,
    rhs: ExpressionId,
    symbol: UnitSymbolId,
) -> Option<(SsaTypeId, SsaTypeId)> {
    thin_initial(inputs, assignment, target, rhs, symbol)
        .or_else(|| map_local::checked(inputs, assignment, target, rhs, symbol))
}

/// The thin initializer has retired before replacement; the new owner has
/// one direct call and retires on its return. In the provider form neither
/// owner reaches the exhaustion/break join. Return the separate physical types.
fn thin_initial(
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
    let (scope, elements, borrowed_element) = if let [provider] = elements.as_slice()
        && matches!(
            statements.get(*provider).ok()?.payload(),
            Statement::For { .. }
        ) {
        let statement = stmt_id(*provider);
        let plan = inputs.ordinary_iteration(statement)?;
        let descriptor = plan.descriptor();
        let UnitSequentialIterationBinding::Name(element) = descriptor.binding() else {
            return None;
        };
        let Statement::For { body, source, .. } = statements.get(*provider).ok()?.payload() else {
            return None;
        };
        let body = statements.get(*body).ok()?;
        let Statement::Block { elements } = body.payload() else {
            return None;
        };
        let element_type = inputs.concrete(descriptor.element_type())?;
        if elements.len() != 3
            || descriptor.provider() != IterationProvider::Sequential(SequentialContainerKind::List)
            || descriptor.source() != expr_id(*source)
            || plan.source_access() != UnitIterationSourceAccess::Shared
            || !matches!(plan.source(), Some(UnitLoanTarget::Place(place)) if place.is_root())
            || !matches!(
                inputs.typed.types().get(element_type),
                Some(UnitTypeKind::Intrinsic {
                    constructor: IntrinsicTypeConstructor::List,
                    ..
                })
            )
        {
            return None;
        }
        let mut checked = [false; 2];
        for exit in plan.exits() {
            let arm = match exit.kind() {
                UnitIterationExitKind::Fallthrough
                    if exit.actions()
                        == [
                            UnitIterationCleanupAction::EndBinding {
                                statement,
                                symbol: *element,
                            },
                            UnitIterationCleanupAction::EndElement(statement),
                        ] =>
                {
                    0
                }
                UnitIterationExitKind::Exhaustion
                    if exit.actions()
                        == [
                            UnitIterationCleanupAction::FinishProvider(statement),
                            UnitIterationCleanupAction::EndSource(statement),
                        ] =>
                {
                    1
                }
                _ => return None,
            };
            if std::mem::replace(&mut checked[arm], true) {
                return None;
            }
        }
        if checked != [true; 2] {
            return None;
        }
        (body.span(), elements, Some(*element))
    } else {
        (scope, elements, None)
    };
    let (declaration, rest) = elements.split_first()?;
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
    let expression = |statement| match statements.get(statement).ok()?.payload() {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let (set, use_call, loop_element) = match rest {
        [set, use_call] => (*set, *use_call, None),
        [loop_statement] => {
            let plan = inputs.owned.iteration(stmt_id(*loop_statement))?;
            let descriptor = plan.descriptor();
            let UnitSequentialIterationBinding::Name(element) = descriptor.binding() else {
                return None;
            };
            if !matches!(descriptor.provider(), IterationProvider::Sequential(_)) {
                return None;
            }
            let Statement::For { body, .. } = statements.get(*loop_statement).ok()?.payload()
            else {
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
            let break_expr = expression(*end)?;
            if !matches!(
                expressions.get(break_expr).ok()?.payload(),
                Expression::Break { .. }
            ) {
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
            (*set, *use_call, Some((*element, *inner)))
        }
        _ => return None,
    };
    if expression(set)? != assignment {
        return None;
    }
    let (_, _, call) = variable(use_call)?;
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
    let replacement = planned_literal(rhs)?;
    let [capture] = replacement.captures.as_slice() else {
        return None;
    };
    if !initial.captures.is_empty() || initial.callable == replacement.callable {
        return None;
    }
    let backing = if let Some((element, inner)) = loop_element {
        let (_, inner_name, inner_value) = variable(inner)?;
        let inner = planned_literal(inner_value)?;
        let [shared] = inner.captures.as_slice() else {
            return None;
        };
        if shared.symbol != element
            || shared.mode != ClosureCaptureMode::Shared
            || shared.effect != ClosureCaptureEffect::Borrow
            || !capture.checked_callable_layout
            || capture.ty != inner.callable
            || capture.mode != ClosureCaptureMode::Owned
            || capture.effect != ClosureCaptureEffect::Move
            || capture.symbol.source_unit() != inputs.source_unit
            || source
                .resolution()
                .symbols()
                .get(capture.symbol.symbol().index())?
                .span()
                != inner_name
        {
            return None;
        }
        None
    } else if let Some(element) = borrowed_element {
        if capture.symbol != element
            || capture.mode != ClosureCaptureMode::Shared
            || capture.effect != ClosureCaptureEffect::Borrow
            || capture.checked_callable_layout
        {
            return None;
        }
        // The provider's known EndBinding/EndElement owns this lifetime, not a
        // lexical List drop. Both callable layouts retire inside this one body.
        None
    } else {
        // The direct replacement instead reborrows one existing owned List;
        // it must not construct a substitute owner from the source's type.
        let symbol = capture.symbol;
        let ty = inputs.concrete(inputs.typed.symbol_type(symbol)?)?;
        if capture.mode != ClosureCaptureMode::Shared
            || capture.effect != ClosureCaptureEffect::Borrow
            || !inputs
                .parameters
                .iter()
                .zip(&inputs.modes)
                .any(|(parameter, mode)| *parameter == symbol && *mode == ParameterMode::Value)
            || !matches!(
                inputs.typed.types().get(ty),
                Some(UnitTypeKind::Intrinsic {
                    constructor: IntrinsicTypeConstructor::List,
                    ..
                })
            )
        {
            return None;
        }
        Some(symbol)
    };

    // One exact physical source for this route. Reuse the existing lazy
    // ordinal index instead of scanning all Unit drops for each function.
    let facts = inputs.owned.drops();
    let drop_scope = if backing.is_some() {
        // The original parameter's value origin is in the signature.
        inputs.scope_span()?
    } else {
        scope
    };
    let ordinals =
        inputs
            .drop_index?
            .candidates(inputs.names, inputs.source_unit, drop_scope, facts)?;
    let mut drops = ordinals
        .iter()
        .copied()
        .filter(|index| facts[*index].target() == UnitDropTarget::Named(symbol));
    let initial_drop = facts[drops.next()?];
    let replacement_index = drops.next()?;
    let replacement_drop = facts[replacement_index];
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
    if let Some(backing) = backing {
        let mut drops = ordinals
            .iter()
            .copied()
            .filter(|index| facts[*index].target() == UnitDropTarget::Named(backing));
        let index = drops.next()?;
        if drops.next().is_some()
            || index <= replacement_index
            || facts[index].point() != replacement_drop.point()
            || facts[index].value_origin()
                != source
                    .resolution()
                    .symbols()
                    .get(backing.symbol().index())?
                    .span()
            || facts[index].is_conditional_temporary()
        {
            return None;
        }
    }
    Some((initial.callable, replacement.callable))
}
