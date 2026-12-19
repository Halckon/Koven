//! Source authority for one full RHS joining an incoming callable owner and a
//! fresh closure which owns the other formal. The actual SSA verifier also
//! checks the two predecessor values and the terminal selected owner.
use super::*;
use lang_frontend::ast::{ExpressionId, StatementId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rhs {
    pub(crate) list: UnitSymbolId,
    pub(crate) list_parameter_span: Span,
    pub(crate) selected: UnitSymbolId,
    pub(crate) control: UnitExpressionId,
    pub(crate) condition: UnitExpressionId,
    pub(crate) local: UnitExpressionId,
    pub(crate) incoming: UnitExpressionId,
    pub(crate) read: UnitExpressionId,
    pub(crate) reader: DeclarationId,
}

fn list_type(typed: &CompilationUnitTypes, ty: UnitTypeId) -> bool {
    matches!(typed.types().get(ty), Some(UnitTypeKind::Intrinsic {
        constructor: IntrinsicTypeConstructor::List, arguments
    }) if matches!(arguments.as_slice(), [element]
        if typed.types().get(*element) == Some(&UnitTypeKind::Builtin(BuiltinType::Int))))
}

pub(super) fn is_input_list(
    typed: &CompilationUnitTypes,
    parameter: &UnitCallableParameter,
) -> bool {
    parameter.mode() == ParameterMode::Value && list_type(typed, parameter.ty())
}

pub(super) fn is_flag(typed: &CompilationUnitTypes, parameter: &UnitCallableParameter) -> bool {
    parameter.mode() == ParameterMode::Borrow
        && typed.types().get(parameter.ty()) == Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
}

fn binding(parsed: &ParsedFile, id: StatementId) -> Option<(Span, ExpressionId)> {
    let Statement::LocalVariable { declaration } =
        parsed.ast().statements().get(id).ok()?.payload()
    else {
        return None;
    };
    let Item::Variable {
        kind: VariableKind::Val,
        name: NameMarker::Present(marker),
        initializer,
        ..
    } = parsed.ast().items().get(*declaration).ok()?.payload()
    else {
        return None;
    };
    Some((*marker, *initializer))
}

pub(super) fn arm_value(parsed: &ParsedFile, arm: StatementId) -> Option<ExpressionId> {
    let [only] = (match parsed.ast().statements().get(arm).ok()?.payload() {
        Statement::Expression { expression } => return ungroup(parsed, *expression),
        Statement::ControlBody { elements } => elements.as_slice(),
        _ => return None,
    }) else {
        return None;
    };
    let Statement::Expression { expression } = parsed.ast().statements().get(*only).ok()?.payload()
    else {
        return None;
    };
    ungroup(parsed, *expression)
}

fn ungroup(parsed: &ParsedFile, mut expression: ExpressionId) -> Option<ExpressionId> {
    while let Expression::Group { expression: inner } =
        parsed.ast().expressions().get(expression).ok()?.payload()
    {
        expression = *inner;
    }
    Some(expression)
}

pub(super) fn worker(
    template: &UnitFunctionTemplate,
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    evidence: &Evidence,
    names: &ValidatedCompilationUnitNames,
    [list, incoming, flag]: [&UnitCallableParameter; 3],
) -> Option<Worker> {
    let unit = template.source_unit;
    let qualify = |id| UnitExpressionId::new(unit, id);
    let original = names.names().source_units().get(unit.index())?;
    if original.source_unit() != unit {
        return None;
    }
    let mut indexed_names = evidence.local_names.borrow_mut();
    let names = indexed_names
        .entry(unit)
        .or_insert_with(|| swap::Names::new(unit, original.resolution()));
    let reference = |id| names.reference(parsed, id);
    let [list_symbol, cb_symbol, flag_symbol] =
        [list.symbol()?, incoming.symbol()?, flag.symbol()?];
    let Item::Function {
        parameters, form, ..
    } = parsed.ast().items().get(template.item).ok()?.payload()
    else {
        return None;
    };
    let [list_decl, cb_decl, _] = parameters.as_slice() else {
        return None;
    };
    let (NameMarker::Present(list_marker), NameMarker::Present(cb_marker)) =
        (list_decl.name, cb_decl.name)
    else {
        return None;
    };
    let body = match form {
        FunctionForm::ImplicitUnitBlock(block)
        | FunctionForm::Explicit {
            body: FunctionBody::Block(block),
            ..
        } => *block,
        _ => return None,
    };
    let Statement::Block { elements } = parsed.ast().statements().get(body).ok()?.payload() else {
        return None;
    };
    let [join, invoke] = elements.as_slice() else {
        return None;
    };
    let (selected_marker, control) = binding(parsed, *join)?;
    let selected = names.binder(selected_marker)?;
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(else_branch),
        ..
    } = parsed.ast().expressions().get(control).ok()?.payload()
    else {
        return None;
    };
    let local = arm_value(parsed, *then_branch)?;
    let opaque = arm_value(parsed, *else_branch)?;
    if reference(*condition) != Some(flag_symbol)
        || reference(opaque) != Some(cb_symbol)
        || owned.callable_origin(qualify(opaque)).map(|f| f.origin())
            != Some(UnitCallableOrigin::Parameter(cb_symbol))
        || typed.expression_type(qualify(control)) != Some(incoming.ty())
        || typed.symbol_type(selected) != Some(incoming.ty())
        || ![local, opaque, control]
            .iter()
            .all(|&x| typed.expression_falls_through(qualify(x)) == Some(true))
    {
        return None;
    }

    let Expression::Lambda {
        move_span: Some(_),
        body,
        ..
    } = parsed.ast().expressions().get(local).ok()?.payload()
    else {
        return None;
    };
    if owned.callable_origin(qualify(local)).map(|f| f.origin())
        != Some(UnitCallableOrigin::Lambda(qualify(local)))
    {
        return None;
    }
    let mut captures = evidence.capture_rows(owned.captures(), qualify(local));
    let capture = captures.next()?;
    if captures.next().is_some()
        || capture.source() != UnitClosureCaptureSource::Symbol(list_symbol)
        || capture.mode() != ClosureCaptureMode::Owned
        || capture.effect() != ClosureCaptureEffect::Move
        || capture.borrow_kind().is_some()
    {
        return None;
    }

    let Statement::LambdaBody { elements } = parsed.ast().statements().get(*body).ok()?.payload()
    else {
        return None;
    };
    let [only] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression { expression: read } =
        parsed.ast().statements().get(*only).ok()?.payload()
    else {
        return None;
    };
    let Expression::Call { arguments, .. } = parsed.ast().expressions().get(*read).ok()?.payload()
    else {
        return None;
    };
    let [list_operand] = arguments.as_slice() else {
        return None;
    };
    let read = qualify(*read);
    let call = typed.call(read)?;
    let UnitCallTarget::Declaration(reader) = call.target() else {
        return None;
    };
    let [argument] = call.arguments() else {
        return None;
    };
    if reference(list_operand.value) != Some(list_symbol)
        || (
            argument.argument_index(),
            argument.parameter_index(),
            argument.mode(),
            argument.parameter_type(),
        ) != (0, 0, ParameterMode::Borrow, list.ty())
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

    let (_, invoke) = binding(parsed, *invoke)?;
    let Expression::Call {
        callee, arguments, ..
    } = parsed.ast().expressions().get(invoke).ok()?.payload()
    else {
        return None;
    };
    let invoke = qualify(invoke);
    let use_call = typed.call(invoke)?;
    if !arguments.is_empty()
        || reference(*callee) != Some(selected)
        || use_call.target() != UnitCallTarget::FunctionValue
        || use_call.aborts()
        || !is_unit(typed, use_call.return_type())
        || owned.call_may_dispatch(invoke) != Some(true)
    {
        return None;
    }

    let control = qualify(control);
    for (symbol, branch, origin) in [(cb_symbol, 0, cb_marker), (list_symbol, 1, list_marker)] {
        let drop = evidence.unique_drop(owned.drops(), symbol)?;
        if !matches!(drop.point(), UnitDropPoint::BranchEntry { control: actual, branch: selected_arm }
            | UnitDropPoint::BranchExit { control: actual, branch: selected_arm }
            if actual == control && selected_arm == branch)
            || drop.value_origin() != origin
            || drop.is_conditional_temporary()
        {
            return None;
        }
    }
    let selected_drop = evidence.unique_drop(owned.drops(), selected)?;
    if selected_drop.point() != UnitDropPoint::CallReturn(invoke)
        || selected_drop.value_origin() != selected_marker
        || selected_drop.is_conditional_temporary()
    {
        return None;
    }
    Some(Worker {
        formal: cb_symbol,
        invoke,
        parameter_span: incoming.span(),
        second: None,
        locals: None,
        invariant_provider: None,
        nested: None,
        forward: None,
        rhs: Some(Rhs {
            list: list_symbol,
            list_parameter_span: list.span(),
            selected,
            control,
            condition: qualify(*condition),
            local: qualify(local),
            incoming: qualify(opaque),
            read,
            reader,
        }),
    })
}
