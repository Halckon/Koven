//! Exact finite nested route: one provider with a zero edge and a single
//! completed body exiting by break. Authenticate the original lexical owners.
use super::*;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    parser::AssignmentOperator,
    type_checking::ContainerConstructionKind,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Nested {
    pub(crate) provider: UnitStatementId,
    pub(crate) jump: UnitExpressionId,
    pub(crate) thin: UnitExpressionId,
    pub(crate) first_local: UnitExpressionId,
    pub(crate) wrapping: UnitExpressionId,
    pub(crate) control: UnitExpressionId,
    pub(crate) condition: UnitExpressionId,
    pub(crate) child: UnitSymbolId,
    pub(crate) parent: UnitSymbolId,
    pub(crate) list: UnitSymbolId,
    pub(crate) allocation: UnitExpressionId,
    pub(crate) child_invoke: UnitExpressionId,
    pub(crate) read: UnitExpressionId,
    pub(crate) reader: DeclarationId,
}

fn statement(parsed: &ParsedFile, id: StatementId) -> Option<&Statement> {
    Some(parsed.ast().statements().get(id).ok()?.payload())
}

fn expr(parsed: &ParsedFile, id: ExpressionId) -> Option<&Expression> {
    Some(parsed.ast().expressions().get(id).ok()?.payload())
}

fn expression(parsed: &ParsedFile, id: StatementId) -> Option<ExpressionId> {
    let Statement::Expression { expression } = statement(parsed, id)? else {
        return None;
    };
    Some(*expression)
}

fn binding(
    parsed: &ParsedFile,
    id: StatementId,
    expected: VariableKind,
) -> Option<(Span, ExpressionId)> {
    let Statement::LocalVariable { declaration } = statement(parsed, id)? else {
        return None;
    };
    let Item::Variable {
        name: NameMarker::Present(marker),
        kind,
        initializer,
        ..
    } = parsed.ast().items().get(*declaration).ok()?.payload()
    else {
        return None;
    };
    (*kind == expected).then_some((*marker, *initializer))
}

fn lambda_body(parsed: &ParsedFile, id: ExpressionId) -> Option<&[StatementId]> {
    let Expression::Lambda {
        move_span: Some(_),
        body,
        parameters,
        ..
    } = expr(parsed, id)?
    else {
        return None;
    };
    let Statement::LambdaBody { elements } = statement(parsed, *body)? else {
        return None;
    };
    parameters.is_empty().then_some(elements)
}

fn owned_capture(
    evidence: &Evidence,
    owned: &dyn UnitLoweringFacts,
    lambda: UnitExpressionId,
    symbol: UnitSymbolId,
) -> Option<()> {
    let mut captures = evidence.capture_rows(owned.captures(), lambda);
    let capture = captures.next()?;
    (captures.next().is_none()
        && owned.callable_origin(lambda).map(|row| row.origin())
            == Some(UnitCallableOrigin::Lambda(lambda))
        && capture.source() == UnitClosureCaptureSource::Symbol(symbol)
        && capture.mode() == ClosureCaptureMode::Owned
        && capture.effect() == ClosureCaptureEffect::Move
        && capture.borrow_kind().is_none())
    .then_some(())
}

fn assignment(parsed: &ParsedFile, id: ExpressionId) -> Option<(ExpressionId, ExpressionId)> {
    let Expression::Assignment {
        target,
        operator: AssignmentOperator::Assign,
        value,
        ..
    } = expr(parsed, id)?
    else {
        return None;
    };
    Some((*target, *value))
}

fn callable_use(
    parsed: &ParsedFile,
    unit: SourceUnitId,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    names: &swap::Names,
    id: ExpressionId,
    symbol: UnitSymbolId,
) -> Option<UnitExpressionId> {
    let Expression::Call {
        callee, arguments, ..
    } = expr(parsed, id)?
    else {
        return None;
    };
    let call_id = UnitExpressionId::new(unit, id);
    let call = typed.call(call_id)?;
    (arguments.is_empty()
        && names.reference(parsed, *callee) == Some(symbol)
        && call.target() == UnitCallTarget::FunctionValue
        && call.receiver().is_none()
        && !call.aborts()
        && is_unit(typed, call.return_type())
        && owned.call_may_dispatch(call_id) == Some(true))
    .then_some(call_id)
}

fn provider_edges(
    unit: SourceUnitId,
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    provider: StatementId,
    source: ExpressionId,
    flags: UnitSymbolId,
    jump: UnitExpressionId,
) -> Option<(UnitStatementId, UnitSymbolId)> {
    let qualified = UnitStatementId::new(unit, provider);
    let plan = owned.iteration(qualified)?;
    let descriptor = plan.descriptor();
    if typed.sequential_iteration(qualified) != Some(descriptor)
        || descriptor.source() != UnitExpressionId::new(unit, source)
        || descriptor.statement() != qualified
        || descriptor.provider() != IterationProvider::Sequential(SequentialContainerKind::List)
        || plan.source_access() != UnitIterationSourceAccess::Shared
        || !matches!(plan.source(), Some(UnitLoanTarget::Place(place)) if place.is_root() && place.root() == flags)
        || typed.types().get(descriptor.element_type())
            != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
    {
        return None;
    }
    let UnitSequentialIterationBinding::Name(flag) = descriptor.binding() else {
        return None;
    };
    let [broken, zero] = plan.exits() else {
        return None;
    };
    if broken.kind() != UnitIterationExitKind::Break(jump)
        || broken.point() != UnitDropPoint::ControlTransfer(jump)
        || zero.kind() != UnitIterationExitKind::Exhaustion
        || zero.point() != UnitDropPoint::LoopExit(qualified)
        || !matches!(expr(parsed, jump.expression())?, Expression::Break { .. })
    {
        return None;
    }
    for (edge, expected_element) in [(broken, true), (zero, false)] {
        let mut matching = edge.actions().iter().filter(|action| {
            matches!(
                action,
                Action::EndElement(_) | Action::FinishProvider(_) | Action::EndSource(_)
            )
        });
        if expected_element && matching.next() != Some(&Action::EndElement(qualified)) {
            return None;
        }
        if matching.next() != Some(&Action::FinishProvider(qualified))
            || matching.next() != Some(&Action::EndSource(qualified))
            || matching.next().is_some()
        {
            return None;
        }
    }
    Some((qualified, *flag))
}

pub(super) fn worker(
    unit: SourceUnitId,
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    evidence: &Evidence,
    validated_names: &ValidatedCompilationUnitNames,
    cb: &UnitCallableParameter,
    flags: &UnitCallableParameter,
    [before, provider, after]: [StatementId; 3],
) -> Option<Worker> {
    let source = validated_names.names().source_units().get(unit.index())?;
    if source.source_unit() != unit {
        return None;
    }
    let mut local_names = evidence.local_names.borrow_mut();
    let names = local_names
        .entry(unit)
        .or_insert_with(|| swap::Names::new(unit, source.resolution()));
    let qualified = |id| UnitExpressionId::new(unit, id);
    let cb_symbol = cb.symbol()?;
    let flags_symbol = flags.symbol()?;

    let (outer_marker, thin) = binding(parsed, before, VariableKind::Var)?;
    let parent = names.binder(outer_marker)?;
    if !lambda_body(parsed, thin)?.is_empty()
        || evidence
            .capture_rows(owned.captures(), qualified(thin))
            .next()
            .is_some()
        || owned
            .callable_origin(qualified(thin))
            .map(|row| row.origin())
            != Some(UnitCallableOrigin::Lambda(qualified(thin)))
    {
        return None;
    }
    let (_, final_call) = binding(parsed, after, VariableKind::Val)?;
    let invoke = callable_use(parsed, unit, typed, owned, names, final_call, parent)?;

    let Statement::For { source, body, .. } = statement(parsed, provider)? else {
        return None;
    };
    let Statement::Block { elements } = statement(parsed, *body)? else {
        return None;
    };
    let [list_stmt, child_stmt, control_stmt, wrap_stmt, break_stmt] = elements.as_slice() else {
        return None;
    };
    let jump = qualified(expression(parsed, *break_stmt)?);
    let (provider, flag) = provider_edges(
        unit,
        parsed,
        typed,
        owned,
        provider,
        *source,
        flags_symbol,
        jump,
    )?;
    let (list_marker, allocation) = binding(parsed, *list_stmt, VariableKind::Val)?;
    let list = names.binder(list_marker)?;
    let list_ty = typed.symbol_type(list)?;
    let allocation_type = typed.container_construction(qualified(allocation))?;
    if allocation_type.kind() != ContainerConstructionKind::ListForm
        || allocation_type.container() != SequentialContainerKind::List
        || allocation_type.container_type() != list_ty
        || typed.types().get(allocation_type.element_type())
            != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
    {
        return None;
    }
    let Expression::Call { arguments, .. } = expr(parsed, allocation)? else {
        return None;
    };
    let [element] = arguments.as_slice() else {
        return None;
    };
    if !matches!(
        expr(parsed, element.value)?,
        Expression::Literal(LiteralKind::Integer(_))
    ) {
        return None;
    }

    let (child_marker, source_cb) = binding(parsed, *child_stmt, VariableKind::Var)?;
    let child = names.binder(child_marker)?;
    if names.reference(parsed, source_cb) != Some(cb_symbol)
        || owned
            .callable_origin(qualified(source_cb))
            .map(|row| row.origin())
            != Some(UnitCallableOrigin::Parameter(cb_symbol))
        || [parent, child]
            .into_iter()
            .any(|symbol| typed.symbol_type(symbol) != Some(cb.ty()))
    {
        return None;
    }

    let control = expression(parsed, *control_stmt)?;
    let Expression::If {
        condition,
        then_branch,
        else_branch: None,
        ..
    } = expr(parsed, control)?
    else {
        return None;
    };
    let Statement::ControlBody { elements } = statement(parsed, *then_branch)? else {
        return None;
    };
    let [replace_stmt] = elements.as_slice() else {
        return None;
    };
    let (replace_target, first_local) = assignment(parsed, expression(parsed, *replace_stmt)?)?;
    let (wrap_target, wrapping) = assignment(parsed, expression(parsed, *wrap_stmt)?)?;
    if names.reference(parsed, *condition) != Some(flag)
        || names.reference(parsed, replace_target) != Some(child)
        || names.reference(parsed, wrap_target) != Some(parent)
    {
        return None;
    }
    owned_capture(evidence, owned, qualified(first_local), list)?;
    owned_capture(evidence, owned, qualified(wrapping), child)?;

    let [reader_stmt] = lambda_body(parsed, first_local)? else {
        return None;
    };
    let read = qualified(expression(parsed, *reader_stmt)?);
    let call = typed.call(read)?;
    let UnitCallTarget::Declaration(reader) = call.target() else {
        return None;
    };
    let [argument] = call.arguments() else {
        return None;
    };
    let Expression::Call { arguments, .. } = expr(parsed, read.expression())? else {
        return None;
    };
    let [actual] = arguments.as_slice() else {
        return None;
    };
    if names.reference(parsed, actual.value) != Some(list)
        || (
            argument.argument_index(),
            argument.parameter_index(),
            argument.mode(),
            argument.parameter_type(),
        ) != (0, 0, ParameterMode::Borrow, list_ty)
        || argument.crosses_thread()
        || call.receiver().is_some()
        || call.borrow_return().is_some()
        || !call.instance().type_arguments().is_empty()
        || call.aborts()
        || !is_unit(typed, call.return_type())
        || owned.call_may_dispatch(read) != Some(true)
    {
        return None;
    }

    let [child_stmt] = lambda_body(parsed, wrapping)? else {
        return None;
    };
    let (_, child_call) = binding(parsed, *child_stmt, VariableKind::Val)?;
    let child_invoke = callable_use(parsed, unit, typed, owned, names, child_call, child)?;
    Some(Worker {
        formal: cb_symbol,
        invoke,
        parameter_span: cb.span(),
        invariant_provider: Some(provider),
        second: None,
        locals: None,
        rhs: None,
        nested: Some(Nested {
            provider,
            jump,
            thin: qualified(thin),
            first_local: qualified(first_local),
            wrapping: qualified(wrapping),
            control: qualified(control),
            condition: qualified(*condition),
            child,
            parent,
            list,
            allocation: qualified(allocation),
            child_invoke,
            read,
            reader,
        }),
    })
}
