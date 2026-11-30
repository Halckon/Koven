//! Authenticate only the closed transfer and terminal scope used by the rotating pair.
use super::*;
use lang_frontend::{
    ownership_checking::{
        UnitIterationCleanupAction as Action, UnitIterationSourceAccess, UnitLoanTarget,
    },
    parser::LiteralKind,
    type_checking::{ContainerConstructionKind, IterationProvider, UnitSequentialIterationBinding},
};

pub(super) struct Site {
    pub(super) scope: StatementId,
    pub(super) provider: UnitStatementId,
    pub(super) body: StatementId,
    pub(super) f: UnitSymbolId,
    pub(super) g: UnitSymbolId,
    pub(super) ga: UnitExpressionId,
    pub(super) fa: UnitExpressionId,
    pub(super) rhs: UnitExpressionId,
    pub(super) first: Retirement,
    pub(super) terminals: [StatementId; 2],
    pub(super) terminal_rows: [Retirement; 2],
    pub(super) thin: SsaTypeId,
    pub(super) captured: SsaTypeId,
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
    let uid = |id| UnitExpressionId::new(inputs.source_unit, id);
    let sid = |id| UnitStatementId::new(inputs.source_unit, id);
    let expression = |id| ast.expressions().get(id).ok();
    let statement = |id| ast.statements().get(id).ok();
    let block = |id| match statement(id)?.payload() {
        Statement::Block { elements } => Some(elements.as_slice()),
        _ => None,
    };
    let expr_stmt = |id| match statement(id)?.payload() {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let decl = |id, expected| {
        let Statement::LocalVariable { declaration } = statement(id)?.payload() else {
            return None;
        };
        let Item::Variable {
            kind,
            name: NameMarker::Present(span),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        (*kind == expected).then_some((*span, *initializer))
    };
    let source_resolution = inputs
        .names
        .names()
        .source_units()
        .get(inputs.source_unit.index())?
        .resolution();
    let name = |id| {
        let node = expression(id)?;
        if !matches!(node.payload(), Expression::Name) {
            return None;
        }
        let span = node.span();
        let symbol = *inputs.references.get(&(span.start(), span.end()))?;
        (symbol.source_unit() == inputs.source_unit).then_some(symbol)
    };
    let symbol_span = |symbol: UnitSymbolId| {
        if symbol.source_unit() != inputs.source_unit {
            return None;
        }
        Some(
            source_resolution
                .symbols()
                .get(symbol.symbol().index())?
                .span(),
        )
    };
    let lambda = |id| {
        let Expression::Lambda {
            body,
            move_span: Some(_),
            parameters,
            ..
        } = expression(id)?.payload()
        else {
            return None;
        };
        if !parameters.is_empty() {
            return None;
        }
        let Statement::LambdaBody { elements } = statement(*body)?.payload() else {
            return None;
        };
        Some(elements.as_slice())
    };
    let assignment = |id| {
        let [element] = block(id)? else {
            return None;
        };
        let id = expr_stmt(*element)?;
        let Expression::Assignment { target, value, .. } = expression(id)?.payload() else {
            return None;
        };
        let checked = inputs.typed.assignment(uid(id))?;
        (checked.target() == uid(*target)
            && checked.value() == uid(*value)
            && checked.operator() == AssignmentOperator::Assign
            && checked.falls_through())
        .then_some((uid(id), name(*target)?, *value))
    };
    let [f_decl, g_decl, loop_stmt, g_call, f_call] = block(scope)? else {
        return None;
    };
    let (f_span, f_init) = decl(*f_decl, VariableKind::Var)?;
    let (g_span, g_init) = decl(*g_decl, VariableKind::Var)?;
    let first_f = inputs.callables.get(&uid(f_init))?;
    let first_g = inputs.callables.get(&uid(g_init))?;
    if !lambda(f_init)?.is_empty()
        || !lambda(g_init)?.is_empty()
        || !first_f.captures.is_empty()
        || !first_g.captures.is_empty()
        || first_f.callable != first_g.callable
        || first_f.thunk == first_g.thunk
    {
        return None;
    }
    let Statement::For { source, body, .. } = statement(*loop_stmt)?.payload() else {
        return None;
    };
    if name(*source)? != *flags {
        return None;
    }
    let provider = sid(*loop_stmt);
    let iteration = inputs.ordinary_iteration(provider)?;
    let descriptor = iteration.descriptor();
    let [a, b] = iteration.exits() else {
        return None;
    };
    let (fall, end) = if a.kind() == UnitIterationExitKind::Fallthrough {
        (a, b)
    } else {
        (b, a)
    };
    if descriptor.source() != uid(*source)
        || descriptor.provider() != IterationProvider::Sequential(SequentialContainerKind::List)
        || descriptor.binding() != &UnitSequentialIterationBinding::Discard
        || inputs.typed.types().get(descriptor.element_type())
            != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        || !matches!(iteration.source(),Some(UnitLoanTarget::Place(place)) if place.is_root() && place.root()==*flags)
        || iteration.source_access() != UnitIterationSourceAccess::Shared
        || !iteration.bindings().is_empty()
        || fall.kind() != UnitIterationExitKind::Fallthrough
        || fall.point() != UnitDropPoint::AfterStatement(sid(*body))
        || fall.actions() != [Action::EndElement(provider)]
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
    let [prior_decl, xs_decl, set_g, set_f] = block(*body)? else {
        return None;
    };
    let (prior_span, f_use) = decl(*prior_decl, VariableKind::Val)?;
    let (xs_span, xs_init) = decl(*xs_decl, VariableKind::Val)?;
    let (ga, g, prior_rhs) = assignment(*set_g)?;
    let (fa, f, rhs) = assignment(*set_f)?;
    if f == g
        || symbol_span(f)? != f_span
        || symbol_span(g)? != g_span
        || name(f_use)? != f
        || symbol_span(name(prior_rhs)?)? != prior_span
    {
        return None;
    }
    for symbol in [f, g, name(prior_rhs)?] {
        let ty = inputs.typed.symbol_type(symbol)?;
        if inputs.typed.copyability(ty) != lang_frontend::type_checking::Copyability::MoveOnly {
            return None;
        }
    }
    let init = inputs.typed.container_construction(uid(xs_init))?;
    let Expression::Call { arguments, .. } = expression(xs_init)?.payload() else {
        return None;
    };
    let [arg] = arguments.as_slice() else {
        return None;
    };
    if init.kind() != ContainerConstructionKind::ListForm
        || init.container() != SequentialContainerKind::List
        || inputs.typed.types().get(init.element_type())
            != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        || !matches!(
            expression(arg.value)?.payload(),
            Expression::Literal(LiteralKind::Integer(_))
        )
    {
        return None;
    }
    let formed = inputs.callables.get(&uid(rhs))?;
    let [capture] = formed.captures.as_slice() else {
        return None;
    };
    if formed.callable == first_f.callable
        || capture.mode != ClosureCaptureMode::Owned
        || capture.effect != ClosureCaptureEffect::Move
        || symbol_span(capture.symbol)? != xs_span
    {
        return None;
    }
    let call = |id, expected, is_callable| {
        let Expression::Call {
            callee, arguments, ..
        } = expression(id)?.payload()
        else {
            return None;
        };
        let actual = inputs.typed.call(uid(id))?;
        if actual.receiver().is_some()
            || actual.aborts()
            || actual.borrow_return().is_some()
            || inputs
                .typed
                .types()
                .get(inputs.typed.expression_type(uid(id))?)
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || inputs.owned.call_may_dispatch(uid(id)) != Some(true)
        {
            return None;
        }
        match (is_callable, arguments.as_slice(), actual.arguments()) {
            (true, [], [])
                if actual.target() == UnitCallTarget::FunctionValue
                    && name(*callee)? == expected =>
            {
                Some(())
            }
            (false, [arg], [mode])
                if matches!(actual.target(), UnitCallTarget::Declaration(_))
                    && name(arg.value)? == expected
                    && mode.mode() == ParameterMode::Borrow =>
            {
                Some(())
            }
            _ => None,
        }
    };
    let [read] = lambda(rhs)? else {
        return None;
    };
    call(expr_stmt(*read)?, capture.symbol, false)?;
    let (_, gd) = decl(*g_call, VariableKind::Val)?;
    let (_, fd) = decl(*f_call, VariableKind::Val)?;
    call(gd, g, true)?;
    call(fd, f, true)?;
    let facts = inputs.owned.drops();
    let row = |point, symbol, origin| {
        let matching;
        let [index] = (if let Some(index) = inputs.drop_index {
            index.emission_rows(point, facts)
        } else {
            matching = facts
                .iter()
                .enumerate()
                .filter_map(|(i, fact)| (fact.point() == point).then_some(i))
                .collect::<Vec<_>>();
            matching.as_slice()
        }) else {
            return None;
        };
        let fact = facts.get(*index)?;
        (fact.point() == point
            && fact.target() == UnitDropTarget::Named(symbol)
            && fact.value_origin() == origin
            && !fact.is_conditional_temporary())
        .then_some(Retirement {
            point,
            row: *index,
            symbol,
            origin,
        })
    };
    let first = row(UnitDropPoint::AfterExpression(uid(prior_rhs)), g, g_span)?;
    let terminal_rows = [
        row(UnitDropPoint::CallReturn(uid(gd)), g, g_span)?,
        row(UnitDropPoint::CallReturn(uid(fd)), f, f_span)?,
    ];
    if first.row == terminal_rows[0].row
        || first.row == terminal_rows[1].row
        || terminal_rows[0].row == terminal_rows[1].row
    {
        return None;
    }
    Some(Site {
        scope,
        provider,
        body: *body,
        f,
        g,
        ga,
        fa,
        rhs: uid(rhs),
        first,
        terminals: [*g_call, *f_call],
        terminal_rows,
        thin: first_f.callable,
        captured: formed.callable,
    })
}
