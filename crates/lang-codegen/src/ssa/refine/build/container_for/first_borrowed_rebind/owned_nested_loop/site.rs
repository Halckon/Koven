//! Exact source and ownership admission for the nested owned carrier.
use super::*;
use lang_frontend::{
    ownership_checking::{UnitIterationCleanupAction as Action, UnitIterationSourceAccess},
    parser::LiteralKind,
    type_checking::{ContainerConstructionKind, IterationProvider, UnitSequentialIterationBinding},
};

#[derive(Clone, Copy)]
pub(super) struct Marker {
    pub(super) symbol: UnitSymbolId,
    pub(super) ty: SsaTypeId,
    pub(super) initializer: Span,
}

pub(super) struct Site {
    pub(super) scope: StatementId,
    pub(super) provider: UnitStatementId,
    pub(super) body: StatementId,
    pub(super) body_exit: UnitIterationExitKind,
    pub(super) terminal: StatementId,
    pub(super) assignment: UnitExpressionId,
    pub(super) symbol: UnitSymbolId,
    pub(super) first: Retirement,
    pub(super) terminal_row: Retirement,
    pub(super) names: (UnitSymbolId, UnitSymbolId),
    pub(super) physical: (
        SsaTypeId,
        crate::ssa::model::FunctionId,
        SsaTypeId,
        crate::ssa::model::FunctionId,
    ),
    pub(super) initial: SsaTypeId,
    pub(super) marker: Option<Marker>,
}

pub(in crate::ssa::refine) fn accepts(inputs: &RefineInputs<'_>) -> bool {
    checked(inputs).is_some()
}

pub(super) fn checked(inputs: &RefineInputs<'_>) -> Option<Site> {
    if inputs.callables.len() != 3
        || inputs.function_item.is_none()
        || inputs.receiver.is_some()
        || !inputs.substitutions.is_empty()
        || inputs.static_self.is_some()
        || inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || inputs.modes.as_slice() != [ParameterMode::Borrow]
        || inputs.typed.types().get(inputs.return_type)
            != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
    {
        return None;
    }
    let [flags] = inputs.parameters.as_slice() else {
        return None;
    };
    let RefineBody::Block(scope) = inputs.body else {
        return None;
    };
    let ast = inputs.parsed.ast();
    let stmt = |id| ast.statements().get(id).ok();
    let expr = |id| ast.expressions().get(id).ok();
    let uid = |id| UnitExpressionId::new(inputs.source_unit, id);
    let sid = |id| UnitStatementId::new(inputs.source_unit, id);
    let reference = |id| {
        let node = expr(id)?;
        let span = node.span();
        if !matches!(node.payload(), Expression::Name) {
            return None;
        }
        let symbol = inputs.references.get(&(span.start(), span.end()))?;
        (symbol.source_unit() == inputs.source_unit).then_some(*symbol)
    };
    let declared_at = |symbol: UnitSymbolId, span| {
        symbol.source_unit() == inputs.source_unit
            && inputs
                .names
                .names()
                .source_units()
                .get(symbol.source_unit().index())
                .and_then(|source| source.resolution().symbols().get(symbol.symbol().index()))
                .is_some_and(|declaration| declaration.span() == span)
    };
    let decl = |id, wanted| {
        let Statement::LocalVariable { declaration } = stmt(id)?.payload() else {
            return None;
        };
        let Item::Variable {
            kind,
            name: NameMarker::Present(name),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        (*kind == wanted).then_some((*name, *initializer))
    };
    let lambda = |id| {
        let Expression::Lambda {
            body,
            move_span: Some(_),
            parameters,
            ..
        } = expr(id)?.payload()
        else {
            return None;
        };
        if !parameters.is_empty() {
            return None;
        }
        let Statement::LambdaBody { elements } = stmt(*body)?.payload() else {
            return None;
        };
        Some(elements)
    };
    let expression_statement = |id| {
        let Statement::Expression { expression } = stmt(id)?.payload() else {
            return None;
        };
        Some(*expression)
    };
    let Statement::Block { elements } = stmt(scope)?.payload() else {
        return None;
    };
    let [init, provider, terminal] = elements.as_slice() else {
        return None;
    };
    let (f_name, initial) = decl(*init, VariableKind::Var)?;
    if !lambda(initial)?.is_empty() {
        return None;
    }
    let thin = inputs.callables.get(&uid(initial))?;
    if !thin.captures.is_empty() {
        return None;
    }

    let Statement::For { source, body, .. } = stmt(*provider)?.payload() else {
        return None;
    };
    if reference(*source)? != *flags {
        return None;
    }
    let provider = sid(*provider);
    let receipt = inputs.ordinary_iteration(provider)?;
    let descriptor = receipt.descriptor();
    let [left, right] = receipt.exits() else {
        return None;
    };
    let (body_exit, end) = if left.kind() == UnitIterationExitKind::Exhaustion {
        (right, left)
    } else {
        (left, right)
    };
    let Statement::Block { elements } = stmt(*body)?.payload() else {
        return None;
    };
    let (marker_decl, xs_decl, g_decl, assignment, jump, element_type) = match elements.as_slice() {
        [xs, g, set] => {
            let (assignment, element_type) = match stmt(*set)?.payload() {
                Statement::Block { elements } => {
                    let [set] = elements.as_slice() else {
                        return None;
                    };
                    (expression_statement(*set)?, BuiltinType::Int)
                }
                _ => (expression_statement(*set)?, BuiltinType::Boolean),
            };
            (None, *xs, *g, assignment, None, element_type)
        }
        [xs, g, set, tail]
            if expression_statement(*tail)
                .and_then(expr)
                .is_some_and(|node| {
                    matches!(
                        node.payload(),
                        Expression::Continue { .. } | Expression::Break { .. }
                    )
                }) =>
        {
            (
                None,
                *xs,
                *g,
                expression_statement(*set)?,
                Some(expression_statement(*tail)?),
                BuiltinType::Boolean,
            )
        }
        [marker, xs, g, set] => (
            Some(*marker),
            *xs,
            *g,
            expression_statement(*set)?,
            None,
            BuiltinType::Int,
        ),
        _ => return None,
    };
    let breaking = jump
        .and_then(expr)
        .is_some_and(|node| matches!(node.payload(), Expression::Break { .. }));
    let (kind, point) = jump.map_or(
        (
            UnitIterationExitKind::Fallthrough,
            UnitDropPoint::AfterStatement(sid(*body)),
        ),
        |jump| {
            (
                if breaking {
                    UnitIterationExitKind::Break(uid(jump))
                } else {
                    UnitIterationExitKind::Continue(uid(jump))
                },
                UnitDropPoint::ControlTransfer(uid(jump)),
            )
        },
    );
    let body_actions = [
        Action::EndElement(provider),
        Action::FinishProvider(provider),
        Action::EndSource(provider),
    ];
    let body_actions = if breaking {
        &body_actions[..]
    } else {
        &body_actions[..1]
    };
    if descriptor.source() != uid(*source)
        || descriptor.provider() != IterationProvider::Sequential(SequentialContainerKind::List)
        || descriptor.binding() != &UnitSequentialIterationBinding::Discard
        || inputs.typed.types().get(descriptor.element_type())
            != Some(&UnitTypeKind::Builtin(element_type))
        || !matches!(receipt.source(), Some(UnitLoanTarget::Place(place)) if place.is_root() && place.root() == *flags)
        || receipt.source_access() != UnitIterationSourceAccess::Shared
        || !receipt.bindings().is_empty()
        || body_exit.kind() != kind
        || body_exit.point() != point
        || body_exit.actions() != body_actions
        || end.kind() != UnitIterationExitKind::Exhaustion
        || end.point() != UnitDropPoint::LoopExit(provider)
        || end.actions()
            != [
                Action::FinishProvider(provider),
                Action::EndSource(provider),
            ]
    {
        return None;
    }

    let (xs_name, xs) = decl(xs_decl, VariableKind::Val)?;
    let (g_name, g) = decl(g_decl, VariableKind::Val)?;
    let init = inputs.typed.container_construction(uid(xs))?;
    let Expression::Call { arguments, .. } = expr(xs)?.payload() else {
        return None;
    };
    let [element] = arguments.as_slice() else {
        return None;
    };
    if init.kind() != ContainerConstructionKind::ListForm
        || init.container() != SequentialContainerKind::List
        || inputs.typed.types().get(init.element_type())
            != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        || !matches!(
            expr(element.value)?.payload(),
            Expression::Literal(LiteralKind::Integer(_))
        )
    {
        return None;
    }
    let Expression::Assignment {
        target, value: rhs, ..
    } = expr(assignment)?.payload()
    else {
        return None;
    };
    let symbol = reference(*target)?;
    let set = inputs.typed.assignment(uid(assignment))?;
    if !declared_at(symbol, f_name)
        || set.target() != uid(*target)
        || set.value() != uid(*rhs)
        || set.operator() != AssignmentOperator::Assign
        || !set.falls_through()
    {
        return None;
    }

    let inner = inputs.callables.get(&uid(g))?;
    let outer = inputs.callables.get(&uid(*rhs))?;
    let [xs_field] = inner.captures.as_slice() else {
        return None;
    };
    let (marker, g_field) = match (marker_decl, outer.captures.as_slice()) {
        (None, [g]) => (None, g),
        (Some(declaration), [marker, g]) => {
            let (name, initializer) = decl(declaration, VariableKind::Val)?;
            let init_node = expr(initializer)?;
            let ty = inputs.typed.types().builtin(BuiltinType::Int)?;
            if !declared_at(marker.symbol, name)
                || marker.symbol == g.symbol
                || marker.symbol == xs_field.symbol
                || marker.mode != ClosureCaptureMode::Owned
                || marker.effect != ClosureCaptureEffect::Copy
                || inputs.typed.symbol_type(marker.symbol) != Some(ty)
                || inputs.typed.expression_type(uid(initializer)) != Some(ty)
                || !matches!(
                    init_node.payload(),
                    Expression::Literal(LiteralKind::Integer(_))
                )
            {
                return None;
            }
            (
                Some(Marker {
                    symbol: marker.symbol,
                    ty: marker.ty,
                    initializer: init_node.span(),
                }),
                g,
            )
        }
        _ => return None,
    };
    if !declared_at(xs_field.symbol, xs_name)
        || !declared_at(g_field.symbol, g_name)
        || xs_field.symbol == g_field.symbol
        || g_field.ty != inner.callable
        || outer.callable == thin.callable
        || [xs_field, g_field].iter().any(|field| {
            field.mode != ClosureCaptureMode::Owned || field.effect != ClosureCaptureEffect::Move
        })
    {
        return None;
    }
    let flags_call = |id, expected, arg| {
        let Expression::Call {
            callee, arguments, ..
        } = expr(id)?.payload()
        else {
            return None;
        };
        let call = inputs.typed.call(uid(id))?;
        if call.receiver().is_some()
            || call.aborts()
            || call.borrow_return().is_some()
            || inputs
                .typed
                .types()
                .get(inputs.typed.expression_type(uid(id))?)
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || inputs.owned.call_may_dispatch(uid(id)) != Some(true)
        {
            return None;
        }
        match (arg, arguments.as_slice(), call.arguments()) {
            (None, [], [])
                if call.target() == UnitCallTarget::FunctionValue
                    && reference(*callee)? == expected =>
            {
                Some(())
            }
            (Some(symbol), [argument], [mode])
                if matches!(call.target(), UnitCallTarget::Declaration(_))
                    && reference(argument.value)? == symbol
                    && mode.mode() == ParameterMode::Borrow =>
            {
                Some(())
            }
            _ => None,
        }
    };
    let [read] = lambda(g)?.as_slice() else {
        return None;
    };
    flags_call(
        expression_statement(*read)?,
        g_field.symbol,
        Some(xs_field.symbol),
    )?;
    let invoke = match (marker, lambda(*rhs)?.as_slice()) {
        (None, [invoke]) => expression_statement(*invoke)?,
        (Some(marker), [copy, invoke]) => {
            let (_, value) = decl(*copy, VariableKind::Val)?;
            if reference(value) != Some(marker.symbol) {
                return None;
            }
            decl(*invoke, VariableKind::Val)?.1
        }
        _ => return None,
    };
    flags_call(invoke, g_field.symbol, None)?;
    let (_, call) = decl(*terminal, VariableKind::Val)?;
    flags_call(call, symbol, None)?;
    let facts = inputs.owned.drops();
    let row = |point| {
        let found;
        let [index] = (if let Some(index) = inputs.drop_index {
            index.emission_rows(point, facts)
        } else {
            found = facts
                .iter()
                .enumerate()
                .filter_map(|(index, fact)| (fact.point() == point).then_some(index))
                .collect::<Vec<_>>();
            found.as_slice()
        }) else {
            return None;
        };
        let fact = facts.get(*index)?;
        (fact.point() == point
            && fact.target() == UnitDropTarget::Named(symbol)
            && fact.value_origin() == f_name
            && !fact.is_conditional_temporary())
        .then_some(Retirement {
            point,
            row: *index,
            symbol,
            origin: fact.value_origin(),
        })
    };
    Some(Site {
        scope,
        provider,
        body: *body,
        body_exit: kind,
        terminal: *terminal,
        assignment: uid(assignment),
        symbol,
        first: row(UnitDropPoint::AfterExpression(uid(*rhs)))?,
        terminal_row: row(UnitDropPoint::CallReturn(uid(call)))?,
        names: (g_field.symbol, xs_field.symbol),
        physical: (outer.callable, outer.thunk, inner.callable, inner.thunk),
        initial: thin.callable,
        marker,
    })
}
