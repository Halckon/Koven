//! A retired Map component environment may be replaced by a distinct concrete
//! environment of the other component, only within the current provider round.
//! The generic rebind consumer still requires the actual old slot to be dead
//! and allocates a separately typed fresh slot.
use super::*;
use lang_frontend::{
    ownership_checking::{MapIterationComponent, UnitClosureCaptureSource},
    parser::AssignmentOperator,
    type_checking::{BuiltinType, MapIterationKind},
};

pub(super) fn checked(
    inputs: &RefineInputs<'_>,
    assignment: ExpressionId,
    target: ExpressionId,
    rhs: ExpressionId,
    symbol: UnitSymbolId,
) -> Option<(SsaTypeId, SsaTypeId)> {
    if inputs.receiver.is_some()
        || inputs.static_self.is_some()
        || !inputs.substitutions.is_empty()
        || inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || inputs.typed.types().builtin(BuiltinType::Unit) != Some(inputs.return_type)
        || inputs.callables.len() != 2
    {
        return None;
    }
    let RefineBody::Block(root) = inputs.body else {
        return None;
    };
    let ast = inputs.parsed.ast();
    let stmt = |id| ast.statements().get(id).ok();
    let expr = |id| ast.expressions().get(id).ok();
    let uid = |id| UnitExpressionId::new(inputs.source_unit, id);
    let sid = |id| UnitStatementId::new(inputs.source_unit, id);
    let span_key = |id| {
        let span = expr(id)?.span();
        Some((span.start(), span.end()))
    };
    let Statement::Block { elements } = stmt(root)?.payload() else {
        return None;
    };
    let [provider] = elements.as_slice() else {
        return None;
    };
    let Statement::For { source, body, .. } = stmt(*provider)?.payload() else {
        return None;
    };
    let map = sid(*provider);
    let plan = inputs.owned.map_iteration(map)?;
    let descriptor = inputs.typed.map_iteration(map)?;
    let (key, value) = (descriptor.key_binding(), descriptor.value_binding());
    let source_id = uid(*source);
    if plan.descriptor() != descriptor
        || descriptor.statement() != map
        || descriptor.source() != source_id
        || descriptor.kind() != MapIterationKind::Map
        || plan.source_access() != UnitIterationSourceAccess::Shared
        || key == value
        || !matches!(expr(*source)?.payload(), Expression::Name)
        || !matches!(plan.source(), Some(UnitLoanTarget::Place(place)) if place.is_root()
            && inputs.references.get(&span_key(*source)?) == Some(&place.root())
            && inputs.parameters.iter().zip(&inputs.modes)
                .any(|(parameter, mode)| *parameter == place.root() && *mode == ParameterMode::Borrow))
    {
        return None;
    }
    for (loan, component, binding) in [
        (&plan.loans()[0], MapIterationComponent::Key, key),
        (&plan.loans()[1], MapIterationComponent::Value, value),
    ] {
        if loan.statement() != map
            || loan.source() != source_id
            || loan.component() != component
            || loan.binding() != binding
            || Some(loan.origin()) != plan.source()
        {
            return None;
        }
    }
    let body_node = stmt(*body)?;
    let Statement::Block { elements } = body_node.payload() else {
        return None;
    };
    let [declaration, replacement, condition, terminal] = elements.as_slice() else {
        return None;
    };
    let Statement::LocalVariable { declaration: item } = stmt(*declaration)?.payload() else {
        return None;
    };
    let Item::Variable {
        kind: VariableKind::Var,
        name: NameMarker::Present(name),
        initializer: original,
        ..
    } = ast.items().get(*item).ok()?.payload()
    else {
        return None;
    };
    let symbols = inputs
        .names
        .names()
        .source_units()
        .get(inputs.source_unit.index())?
        .resolution()
        .symbols();
    if symbol.source_unit() != inputs.source_unit
        || symbols.get(symbol.symbol().index())?.span() != *name
    {
        return None;
    }
    let expression = |statement| match stmt(statement)?.payload() {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    if expression(*replacement)? != assignment {
        return None;
    }
    let Expression::Assignment {
        target: actual_target,
        value: actual_rhs,
        ..
    } = expr(assignment)?.payload()
    else {
        return None;
    };
    let assign = inputs.typed.assignment(uid(assignment))?;
    if (*actual_target, *actual_rhs) != (target, rhs)
        || assign.expression() != uid(assignment)
        || assign.target() != uid(target)
        || assign.value() != uid(rhs)
        || assign.operator() != AssignmentOperator::Assign
        || !assign.falls_through()
        || !matches!(expr(target)?.payload(), Expression::Name)
    {
        return None;
    }

    // The real conditional transfer and the one continuing invocation must
    // retire their own current-round environment. Neither binding can cross
    // the iteration header; Continue retains the provider itself.
    let branch = expression(*condition)?;
    let Expression::If {
        condition: selector,
        then_branch,
        else_branch: None,
        ..
    } = expr(branch)?.payload()
    else {
        return None;
    };
    if inputs.typed.expression_type(uid(*selector))
        != inputs.typed.types().builtin(BuiltinType::Boolean)
    {
        return None;
    }
    let (Statement::Block { elements } | Statement::ControlBody { elements }) =
        stmt(*then_branch)?.payload()
    else {
        return None;
    };
    let [jump] = elements.as_slice() else {
        return None;
    };
    let jump = expression(*jump)?;
    let transfer = match expr(jump)?.payload() {
        Expression::Break { .. } => UnitIterationExitKind::Break(uid(jump)),
        Expression::Continue { .. }
            if inputs.typed.expression_falls_through(uid(jump)) == Some(false) =>
        {
            UnitIterationExitKind::Continue(uid(jump))
        }
        Expression::Return { value: None, .. }
            if inputs.typed.expression_falls_through(uid(jump)) == Some(false) =>
        {
            UnitIterationExitKind::Return(uid(jump))
        }
        _ => return None,
    };
    let call = expression(*terminal)?;
    let Expression::Call {
        callee, arguments, ..
    } = expr(call)?.payload()
    else {
        return None;
    };
    let (callee, target_key) = (span_key(*callee)?, span_key(target)?);
    let dispatch = inputs.typed.call(uid(call))?;
    if !arguments.is_empty()
        || !dispatch.arguments().is_empty()
        || dispatch.target() != UnitCallTarget::FunctionValue
        || dispatch.aborts()
        || dispatch.receiver().is_some()
        || inputs.typed.types().builtin(BuiltinType::Unit) != Some(dispatch.return_type())
        || inputs.owned.call_may_dispatch(uid(call)) != Some(true)
        || inputs.references.get(&callee) != Some(&symbol)
        || inputs.references.get(&target_key) != Some(&symbol)
        || inputs
            .references
            .range((body_node.span().start(), 0)..(body_node.span().end(), 0))
            .any(|(site, referred)| *referred == symbol && *site != callee && *site != target_key)
    {
        return None;
    }

    let formation = |expression| {
        let formation = uid(ungroup(inputs.parsed, expression, inputs.span).ok()?);
        let literal = inputs.callables.get(&formation)?;
        let [capture] = literal.captures.as_slice() else {
            return None;
        };
        let ty = if capture.symbol == key {
            descriptor.key_type()
        } else if capture.symbol == value {
            descriptor.value_type()
        } else {
            return None;
        };
        if capture.mode != ClosureCaptureMode::Shared
            || capture.effect != ClosureCaptureEffect::Borrow
            || capture.borrow_kind != Some(lang_frontend::ownership_checking::LoanKind::Shared)
            || capture.checked_callable_layout
            || capture.captured_view.is_some()
            || Some(capture.unit_ty) != inputs.concrete(ty)
        {
            return None;
        }
        Some((formation, literal, capture.symbol))
    };
    let (old_id, old, old_source) = formation(*original)?;
    let (new_id, new, new_source) = formation(rhs)?;
    // Each formation has authenticated a distinct actual Map component. Both
    // directions are valid only with the exact ordered transfer receipts below.
    if old_id == new_id
        || old_source == new_source
        || old.callable == new.callable
        || old.thunk == new.thunk
    {
        return None;
    }

    // Exact drop identities of the old source and two disjoint new-source exits.
    // Reuse the ordinal scope index; no cross-unit scans or fabricated owner IDs.
    let drop_facts = inputs.owned.drops();
    let ordinals = inputs.drop_index?.candidates(
        inputs.names,
        inputs.source_unit,
        body_node.span(),
        drop_facts,
    )?;
    let mut matching = ordinals
        .iter()
        .copied()
        .filter_map(|i| drop_facts.get(i))
        .filter(|drop| drop.target() == UnitDropTarget::Named(symbol));
    let rows = [matching.next()?, matching.next()?, matching.next()?];
    if matching.next().is_some() || rows.iter().any(|drop| drop.is_conditional_temporary()) {
        return None;
    }
    let original_point = UnitDropPoint::AfterStatement(sid(*declaration));
    let jump_point = UnitDropPoint::ControlTransfer(uid(jump));
    let call_point = UnitDropPoint::CallReturn(uid(call));
    let exact = |point| {
        let mut matches = rows.into_iter().filter(|drop| drop.point() == point);
        let row = matches.next()?;
        matches.next().is_none().then_some(row)
    };
    let (old_drop, jump_drop, call_drop) = (
        exact(original_point)?,
        exact(jump_point)?,
        exact(call_point)?,
    );
    let assignment_span = expr(assignment)?.span();
    if old_drop.value_origin() != *name
        || jump_drop.value_origin() != assignment_span
        || call_drop.value_origin() != assignment_span
    {
        return None;
    }

    // The checked provider's jump destroys only the replacement (its exact
    // capture end followed by its owner drop), then value/key. Break and bare
    // Return finish the provider; Continue instead advances the same live source.
    // Fallthrough keeps no environment: terminal CallReturn already dropped it.
    // Exhaustion includes zero rounds and cannot mention either local owner.
    use UnitIterationCleanupAction as Action;
    let mut jump_seen = false;
    let mut fallthrough_seen = false;
    let mut exhausted_seen = false;
    for exit in plan.exits() {
        match exit.kind() {
            kind if kind == transfer && exit.point() == jump_point && !jump_seen => {
                let [
                    Action::EndCaptureLoan {
                        closure,
                        source: UnitClosureCaptureSource::Symbol(capture),
                    },
                    Action::Drop(drop),
                    Action::EndBinding {
                        statement: a,
                        symbol: v,
                    },
                    Action::EndBinding {
                        statement: b,
                        symbol: k,
                    },
                    remaining @ ..,
                ] = exit.actions()
                else {
                    return None;
                };
                if *closure != new_id
                    || *capture != new_source
                    || drop != jump_drop
                    || (*a, *b) != (map, map)
                    || (*v, *k) != (value, key)
                {
                    return None;
                }
                match transfer {
                    UnitIterationExitKind::Break(_) | UnitIterationExitKind::Return(_)
                        if matches!(
                            remaining,
                            [Action::FinishProvider(finish), Action::EndSource(end)]
                                if (*finish, *end) == (map, map)
                        ) => {}
                    UnitIterationExitKind::Continue(_) if remaining.is_empty() => {}
                    _ => return None,
                }
                jump_seen = true;
            }
            UnitIterationExitKind::Fallthrough
                if !fallthrough_seen
                    && exit.point() == UnitDropPoint::AfterStatement(sid(*body)) =>
            {
                if !matches!(exit.actions(), [Action::EndBinding { statement: a, symbol: v },
                    Action::EndBinding { statement: b, symbol: k }]
                    if (*a,*b,*v,*k) == (map,map,value,key))
                {
                    return None;
                }
                fallthrough_seen = true;
            }
            UnitIterationExitKind::Exhaustion
                if !exhausted_seen && exit.point() == UnitDropPoint::LoopExit(map) =>
            {
                if !matches!(exit.actions(), [Action::FinishProvider(a), Action::EndSource(b)] if (*a,*b) == (map,map))
                {
                    return None;
                }
                exhausted_seen = true;
            }
            _ => return None,
        }
    }
    (jump_seen && fallthrough_seen && exhausted_seen).then_some((old.callable, new.callable))
}
