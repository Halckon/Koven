//! Qualified closed lexical site and authentic frontend drop/provider receipt.
use super::*;

pub(in crate::ssa::refine) fn checked_first_body(
    inputs: &RefineInputs<'_>,
) -> Option<SelectedListSite> {
    if inputs.function_item.is_none()
        || inputs.callables.len() != 3
        || inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || inputs.receiver.is_some()
        || !inputs.substitutions.is_empty()
        || inputs.static_self.is_some()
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
    let stmt = |id| ast.statements().get(id).ok().map(|n| n.payload());
    let expr = |id| ast.expressions().get(id).ok();
    let uid = |id| UnitExpressionId::new(inputs.source_unit, id);
    let sid = |id| UnitStatementId::new(inputs.source_unit, id);
    let reference = |id| {
        let n = expr(id)?;
        matches!(n.payload(), Expression::Name).then_some(())?;
        let span = n.span();
        let sym = *inputs.references.get(&(span.start(), span.end()))?;
        (sym.source_unit() == inputs.source_unit).then_some(sym)
    };
    let expression = |id| match stmt(id)? {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let local = |id, wanted| {
        let Statement::LocalVariable { declaration } = stmt(id)? else {
            return None;
        };
        let Item::Variable {
            name: NameMarker::Present(name),
            initializer,
            kind,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        (*kind == wanted).then_some((*name, *initializer))
    };
    let decl = |sym: UnitSymbolId, span| {
        sym.source_unit() == inputs.source_unit
            && inputs
                .names
                .names()
                .source_units()
                .get(sym.source_unit().index())
                .and_then(|source| source.resolution().symbols().get(sym.symbol().index()))
                .is_some_and(|row| row.span() == span)
    };
    let Statement::Block { elements } = stmt(scope)? else {
        return None;
    };
    let [initial_f, provider, terminal] = elements.as_slice() else {
        return None;
    };
    let (f_span, f_value) = local(*initial_f, VariableKind::Var)?;
    let thin = inputs.callables.get(&uid(f_value))?;
    if !thin.captures.is_empty() {
        return None;
    }
    let Statement::For { source, body, .. } = stmt(*provider)? else {
        return None;
    };
    let provider = sid(*provider);
    let iteration = inputs.ordinary_iteration(provider)?;
    if reference(*source)? != *flags
        || iteration.descriptor().source() != uid(*source)
        || !matches!(iteration.source(), Some(UnitLoanTarget::Place(p)) if p.is_root() && p.root() == *flags)
        || iteration.source_access()
            != lang_frontend::ownership_checking::UnitIterationSourceAccess::Shared
        || iteration.descriptor().provider()
            != IterationProvider::Sequential(SequentialContainerKind::List)
        || inputs
            .typed
            .types()
            .get(iteration.descriptor().element_type())
            != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
    {
        return None;
    }
    let Statement::Block { elements } = stmt(*body)? else {
        return None;
    };
    let [initialize, choice, form_inner, outer, transfer] = elements.as_slice() else {
        return None;
    };
    let (xs_span, xs_init) = local(*initialize, VariableKind::Var)?;
    let (g_span, g_init) = local(*form_inner, VariableKind::Val)?;
    let (next_span, next_init) = local(*outer, VariableKind::Val)?;
    let [xs] = inputs.callables.get(&uid(g_init))?.captures.as_slice() else {
        return None;
    };
    let [g] = inputs.callables.get(&uid(next_init))?.captures.as_slice() else {
        return None;
    };
    if !decl(xs.symbol, xs_span)
        || !decl(g.symbol, g_span)
        || [xs, g].into_iter().any(|cap| {
            cap.mode != ClosureCaptureMode::Owned || cap.effect != ClosureCaptureEffect::Move
        })
    {
        return None;
    }
    let root_ty = inputs.typed.symbol_type(xs.symbol)?;
    let ctor = |id| {
        let c = inputs.typed.container_construction(uid(id))?;
        let Expression::Call { arguments, .. } = expr(id)?.payload() else {
            return None;
        };
        let [element] = arguments.as_slice() else {
            return None;
        };
        (matches!(
            expr(element.value)?.payload(),
            Expression::Literal(lang_frontend::parser::LiteralKind::Integer(_))
        ) && c.kind() == lang_frontend::type_checking::ContainerConstructionKind::ListForm
            && c.container() == SequentialContainerKind::List
            && c.parameter_modes().len() == 1
            && inputs.typed.expression_type(uid(id)) == Some(root_ty))
        .then_some(())
    };
    ctor(xs_init)?;
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(other),
        ..
    } = expr(expression(*choice)?)?.payload()
    else {
        return None;
    };
    let flag = reference(*condition)?;
    if iteration.descriptor().binding()
        != &lang_frontend::type_checking::UnitSequentialIterationBinding::Name(flag)
    {
        return None;
    }
    for arm in [*then_branch, *other] {
        let Statement::ControlBody { elements } = stmt(arm)? else {
            return None;
        };
        let [item] = elements.as_slice() else {
            return None;
        };
        let Expression::Assignment {
            target,
            value,
            operator: AssignmentOperator::Assign,
            ..
        } = expr(expression(*item)?)?.payload()
        else {
            return None;
        };
        if reference(*target)? != xs.symbol {
            return None;
        }
        ctor(*value)?;
    }
    let Expression::Assignment {
        target,
        value,
        operator: AssignmentOperator::Assign,
        ..
    } = expr(expression(*transfer)?)?.payload()
    else {
        return None;
    };
    let prior = reference(*target)?;
    let outer_symbol = reference(*value)?;
    let assignment = uid(expression(*transfer)?);
    let typed = inputs.typed.assignment(assignment)?;
    if !decl(prior, f_span)
        || !decl(outer_symbol, next_span)
        || typed.target() != uid(*target)
        || typed.value() != uid(*value)
        || !typed.falls_through()
    {
        return None;
    }
    let (_, terminal_call) = local(*terminal, VariableKind::Val)?;
    let Expression::Call {
        callee, arguments, ..
    } = expr(terminal_call)?.payload()
    else {
        return None;
    };
    let terminal_id = uid(terminal_call);
    let call = inputs.typed.call(terminal_id)?;
    if !arguments.is_empty()
        || reference(*callee)? != prior
        || call.target() != UnitCallTarget::FunctionValue
        || call.receiver().is_some()
        || call.borrow_return().is_some()
        || call.aborts()
        || !call.arguments().is_empty()
        || inputs.owned.call_may_dispatch(terminal_id) != Some(true)
        || inputs
            .typed
            .types()
            .get(inputs.typed.expression_type(terminal_id)?)
            != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
    {
        return None;
    }
    let origin_matches = |point, symbol, origin| {
        let drops = inputs.owned.drops();
        let found;
        let [ordinal] = (if let Some(index) = inputs.drop_index {
            index.emission_rows(point, drops)
        } else {
            found = drops
                .iter()
                .enumerate()
                .filter_map(|(idx, row)| (row.point() == point).then_some(idx))
                .collect::<Vec<_>>();
            found.as_slice()
        }) else {
            return false;
        };
        drops.get(*ordinal).is_some_and(|row| {
            row.point() == point
                && row.target() == UnitDropTarget::Named(symbol)
                && row.value_origin() == origin
                && !row.is_conditional_temporary()
        })
    };
    let control = uid(expression(*choice)?);
    if !origin_matches(
        UnitDropPoint::AfterStatement(sid(*initialize)),
        xs.symbol,
        xs_span,
    ) || !origin_matches(
        UnitDropPoint::BranchExit { control, branch: 0 },
        prior,
        f_span,
    ) || !origin_matches(
        UnitDropPoint::BranchExit { control, branch: 1 },
        prior,
        f_span,
    ) || !origin_matches(UnitDropPoint::CallReturn(uid(terminal_call)), prior, f_span)
    {
        return None;
    }
    use lang_frontend::ownership_checking::UnitIterationCleanupAction as Action;
    let [left, right] = iteration.exits() else {
        return None;
    };
    let (fall, end) = if left.kind() == UnitIterationExitKind::Fallthrough {
        (left, right)
    } else {
        (right, left)
    };
    if fall.kind() != UnitIterationExitKind::Fallthrough
        || fall.point() != UnitDropPoint::AfterStatement(sid(*body))
        || end.kind() != UnitIterationExitKind::Exhaustion
        || end.point() != UnitDropPoint::LoopExit(provider)
        || end.actions()
            != [
                Action::FinishProvider(provider),
                Action::EndSource(provider),
            ]
        || !matches!(fall.actions(),
            [Action::EndElement(p)] if *p == provider)
            && !matches!(fall.actions(), [Action::EndBinding { statement, symbol }, Action::EndElement(p)]
            if *statement == provider && *symbol == flag && *p == provider)
    {
        return None;
    }
    Some(SelectedListSite {
        provider,
        body: *body,
        initialize: *initialize,
        choice: *choice,
        form_inner: *form_inner,
        flag,
        xs: xs.symbol,
        prior,
        inner: uid(g_init),
        inner_symbol: g.symbol,
        form_outer: *outer,
        outer: uid(next_init),
        outer_symbol,
        transfer: *transfer,
        assignment,
        scope: sid(scope),
        terminal: sid(*terminal),
        call: uid(terminal_call),
    })
}
