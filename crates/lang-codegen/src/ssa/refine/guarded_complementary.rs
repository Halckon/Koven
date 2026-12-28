//! Independent source/route authentication for SPEC-1446. No alternative
//! route or generic partial-resource shortcut may grant this guarded receipt.
use super::{RefineBody, RefineInputs};
use lang_frontend::{
    ast::StatementId,
    name_resolution::{SymbolKind, UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{UnitDropPoint, UnitDropTarget, UnitValueDeliveryKind},
    parser::{
        Expression, FunctionBody, FunctionForm, Item, NameMarker, Statement, StringPart,
        VariableKind,
    },
    type_checking::{
        BuiltinType, CallableResultSource, ParameterMode, UnitCallTarget, UnitCallableTarget,
        UnitExpressionId, UnitItemId, UnitStatementId,
    },
};

pub(super) fn authenticates(inputs: &RefineInputs<'_>) -> bool {
    checked(inputs).is_some()
}

fn checked(inputs: &RefineInputs<'_>) -> Option<()> {
    let physical = inputs.partial_resource?;
    let (caller, proof) = physical.guarded?;
    let guarded = proof.guarded_complementary()?;
    let third = guarded.third_sibling();
    let column = proof.additional_column()?;
    let (_, second) = physical.additional?;
    let item = inputs.function_item?;
    let source = inputs.source_unit;
    let typed = inputs.typed;
    let ast = inputs.parsed.ast();
    let bool_ty = typed.types().builtin(BuiltinType::Boolean)?;
    let unit_ty = typed.types().builtin(BuiltinType::Unit)?;
    if caller != UnitItemId::new(source, item)
        || inputs.receiver.is_some()
        || inputs.static_self.is_some()
        || inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || inputs.return_type != unit_ty
        || !inputs.substitutions.is_empty()
        || !inputs.callables.is_empty()
        || inputs.indexed_borrow_preparation.is_some()
        || inputs.nullable_lexical_resource.is_some()
        || inputs.when_resource.is_some()
        || inputs.loop_resource.is_some()
        || inputs.constant_owned.is_some()
        || inputs.direct_capture_worker.is_some()
        || inputs
            .direct_capture_calls
            .is_some_and(|rows| !rows.is_empty())
        || inputs.rotating.is_some()
        || inputs.mixed_owned_break.is_some()
        || inputs.mixed_owned_wrapper.is_some()
        || inputs.alternative_owned.is_some()
        || inputs.previous_choices.is_some()
        || inputs.guarded_captures.is_some()
        || inputs.owned.selected_owned_function(caller).is_some()
        || inputs.owned.nullable_owned_loop(typed, caller).is_some()
        || inputs.owned.scoped_nested_callable(caller).is_some()
        || inputs.owned.conditional_break(typed, caller).is_some()
        || inputs.owned.requires_named_owned_body(caller)
        || inputs.source_plan.has_scoped_calls(inputs.source_token)
        || inputs
            .source_plan
            .has_pending_owned_calls(inputs.source_token)
        || inputs.source_plan.requires_thin_owned(inputs.source_token)
        || inputs.parameters.as_slice() != guarded.selectors().as_slice()
        || inputs.modes.as_slice() != [ParameterMode::Borrow, ParameterMode::Borrow]
        || physical.control != proof.control()
        || physical.resource != proof.resource()
        || physical.edge.root != proof.root()
        || second.root != column.root()
        || physical.edge.absent_arm != 0
        || second.absent_arm != 1
        || proof.absent_arm() != 0
        || !column.consumes_on_opposite_arm()
        || physical.edge.point != UnitDropPoint::ControlTransfer(proof.returned())
        || second.point != physical.edge.point
    {
        return None;
    }
    let key = inputs.source_plan.source(inputs.source_token)?;
    let UnitCallableTarget::Declaration(id) = key.target() else {
        return None;
    };
    let index = inputs.names.names().index();
    let declaration = index.declarations().get(id.index())?;
    if key.is_specialized()
        || inputs.source_plan.is_pending_owned_instance(key)
        || declaration.id() != id
        || declaration.root() != item
        || declaration.source_unit() != source
        || declaration.kind() != SymbolKind::Function
    {
        return None;
    }
    let registry = index.source_units().get(source.index())?;
    if registry.id() != source || registry.source_id() != inputs.span.source_id() {
        return None;
    }
    let resolution = inputs
        .names
        .names()
        .source_units()
        .get(source.index())?
        .resolution();
    let Item::Function {
        parameters,
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                ..
            },
        ..
    } = ast.items().get(item).ok()?.payload()
    else {
        return None;
    };
    if !matches!(inputs.body,RefineBody::Block(actual) if actual==*body) {
        return None;
    }
    let source_symbol = |name: NameMarker, kind: SymbolKind| {
        let NameMarker::Present(span) = name else {
            return None;
        };
        let mut rows = resolution
            .symbols()
            .iter()
            .filter(|row| row.span() == span && row.kind() == kind && !row.is_synthetic());
        let row = rows.next()?;
        rows.next()
            .is_none()
            .then_some(UnitSymbolId::new(source, row.id()))
    };
    let [a, b] = parameters.as_slice() else {
        return None;
    };
    if [
        source_symbol(a.name, SymbolKind::ValueParameter)?,
        source_symbol(b.name, SymbolKind::ValueParameter)?,
    ] != guarded.selectors()
        || guarded
            .selectors()
            .iter()
            .any(|symbol| typed.symbol_type(*symbol) != Some(bool_ty))
    {
        return None;
    }
    let expr = |id: UnitExpressionId| {
        (id.source_unit() == source)
            .then(|| ast.expressions().get(id.expression()).ok())
            .flatten()
    };
    let statement_expr = |id: StatementId| match ast.statements().get(id).ok()?.payload() {
        Statement::Expression { expression } => Some(UnitExpressionId::new(source, *expression)),
        _ => None,
    };
    let single_arm = |id: StatementId| {
        let Statement::ControlBody { elements } = ast.statements().get(id).ok()?.payload() else {
            return None;
        };
        let [single] = elements.as_slice() else {
            return None;
        };
        statement_expr(*single)
    };
    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    let (a, b, c, outer, output, returned) = match (elements.as_slice(), third) {
        ([a, b, c, outer, output, returned], None) => (a, b, c, outer, output, returned),
        ([a, b, c, fourth, outer, output, returned], Some(third)) => {
            let (root, formation, origin) = third.birth();
            let Statement::LocalVariable { declaration } =
                ast.statements().get(*fourth).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name,
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            if *name != NameMarker::Present(origin)
                || source_symbol(*name, SymbolKind::Variable)? != root
                || UnitExpressionId::new(source, *initializer) != formation
                || typed.symbol_type(root) != Some(proof.resource())
                || guarded.roots().contains(&root)
                || guarded.selectors().contains(&root)
                || guarded.false_local().is_some()
            {
                return None;
            }
            (a, b, c, outer, output, returned)
        }
        _ => return None,
    };
    for (i, statement) in [*a, *b, *c].into_iter().enumerate() {
        let Statement::LocalVariable { declaration } =
            ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name,
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        let formation = UnitExpressionId::new(source, *initializer);
        if *name != NameMarker::Present(guarded.origins()[i])
            || source_symbol(*name, SymbolKind::Variable)? != guarded.roots()[i]
            || formation != guarded.formations()[i]
            || typed.symbol_type(guarded.roots()[i]) != Some(proof.resource())
            || typed.construction(formation)?.result_type() != proof.resource()
        {
            return None;
        }
    }
    if statement_expr(*outer)? != guarded.outer()
        || statement_expr(*output)? != guarded.output()
        || statement_expr(*returned)? != proof.returned()
        || !matches!(
            expr(proof.returned())?.payload(),
            Expression::Return { value: None, .. }
        )
    {
        return None;
    }
    let Expression::If {
        condition,
        then_branch,
        else_branch,
        ..
    } = expr(guarded.outer())?.payload()
    else {
        return None;
    };
    if UnitExpressionId::new(source, *condition) != guarded.conditions()[0]
        || single_arm(*then_branch)? != proof.control()
        || else_branch.map(|id| UnitStatementId::new(source, id)) != guarded.false_arm()
    {
        return None;
    }
    if let Some(branch) = else_branch {
        let Statement::ControlBody { elements } = ast.statements().get(*branch).ok()?.payload()
        else {
            return None;
        };
        match (elements.as_slice(), guarded.false_local(), third) {
            ([], None, None) => {}
            ([only], None, Some(third)) => {
                let (arm, call, _, _, _) = third.delivery();
                if arm != UnitStatementId::new(source, *branch) || statement_expr(*only)? != call {
                    return None;
                }
            }
            ([binding, printed], Some((root, formation, origin, output)), None) => {
                let Statement::LocalVariable { declaration } =
                    ast.statements().get(*binding).ok()?.payload()
                else {
                    return None;
                };
                let Item::Variable {
                    name,
                    kind: VariableKind::Val,
                    initializer,
                    ..
                } = ast.items().get(*declaration).ok()?.payload()
                else {
                    return None;
                };
                if *name != NameMarker::Present(origin)
                    || source_symbol(*name, SymbolKind::Variable)? != root
                    || UnitExpressionId::new(source, *initializer) != formation
                    || statement_expr(*printed)? != output
                    || guarded.roots().contains(&root)
                    || guarded.selectors().contains(&root)
                    || typed.symbol_type(root) != Some(proof.resource())
                {
                    return None;
                }
                let ctor = typed.construction(formation)?;
                let [arg] = ctor.arguments() else {
                    return None;
                };
                if ctor.expression() != formation
                    || ctor.result_type() != proof.resource()
                    || arg.parameter_index() != 0
                    || arg.evaluation_index() != 0
                    || arg.parameter_type() != typed.types().builtin(BuiltinType::String)?
                    || !matches!(expr(arg.argument())?.payload(), Expression::String { parts } if parts.iter().all(|p| matches!(p, StringPart::Text(_))))
                {
                    return None;
                }
                let actual = inputs
                    .drop_index?
                    .unique_named_drop(root, inputs.owned.drops())?;
                if actual.value_origin() != origin
                    || actual.is_conditional_temporary()
                    || actual.point()
                        != UnitDropPoint::AfterStatement(UnitStatementId::new(source, *branch))
                {
                    return None;
                }
            }
            _ => return None,
        }
    } else if guarded.false_local().is_some() || third.is_some() {
        return None;
    }
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(other),
        ..
    } = expr(proof.control())?.payload()
    else {
        return None;
    };
    if UnitExpressionId::new(source, *condition) != guarded.conditions()[1]
        || single_arm(*then_branch)? != proof.call()
        || single_arm(*other)? != column.call()
    {
        return None;
    }
    let referenced = |span| {
        let [row] = inputs.names.names().references_at(source, span) else {
            return None;
        };
        match row.target() {
            UnitReferenceTarget::Symbol(symbol) => Some(*symbol),
            _ => None,
        }
    };
    for (condition, symbol) in guarded.conditions().into_iter().zip(guarded.selectors()) {
        let node = expr(condition)?;
        if !matches!(node.payload(), Expression::Name)
            || referenced(node.span()) != Some(symbol)
            || typed.expression_type(condition) != Some(bool_ty)
        {
            return None;
        }
    }
    for (call, target, edge) in [
        (proof.call(), proof.callee(), physical.edge),
        (column.call(), column.callee(), second),
    ] {
        let node = expr(call)?;
        let Expression::Call { arguments, .. } = node.payload() else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let arg = UnitExpressionId::new(source, argument.value);
        let operand = expr(arg)?;
        let desc = typed.call(call)?;
        let [mapped] = desc.arguments() else {
            return None;
        };
        let UnitCallableTarget::Declaration(target) = target else {
            return None;
        };
        let site = inputs.source_plan.call_site(inputs.source_token, call)?;
        let key = site.dispatch_key()?;
        let mut delivery = inputs
            .owned
            .value_deliveries()
            .iter()
            .filter(|row| row.call() == call && row.argument() == arg);
        let moved = delivery.next()?;
        if delivery.next().is_some()
            || moved.kind() != UnitValueDeliveryKind::Move
            || !moved
                .place()
                .is_some_and(|place| place.is_root() && place.root() == edge.root)
            || !matches!(operand.payload(), Expression::Name)
            || referenced(operand.span()) != Some(edge.root)
            || desc.target() != UnitCallTarget::Declaration(target)
            || desc.receiver().is_some()
            || desc.aborts()
            || desc.return_type() != unit_ty
            || desc.result_source() != CallableResultSource::Owned
            || mapped.mode() != ParameterMode::Value
            || mapped.parameter_type() != proof.resource()
            || mapped.argument_index() != 0
            || mapped.parameter_index() != 0
            || mapped.crosses_thread()
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || !inputs.owned.call_argument_completed(arg)
            || key.is_specialized()
            || key.target() != UnitCallableTarget::Declaration(target)
            || !site.delegation().is_empty()
            || inputs.function_ids.get(key) != Some(&edge.callee)
            || edge.call_span != node.span()
        {
            return None;
        }
    }
    for call in [
        Some(guarded.output()),
        guarded.false_local().map(|(_, _, _, output)| output),
    ]
    .into_iter()
    .flatten()
    {
        let Expression::Call { arguments, .. } = expr(call)?.payload() else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let arg = UnitExpressionId::new(source, argument.value);
        let Expression::String { parts } = expr(arg)?.payload() else {
            return None;
        };
        let output = typed.call(call)?;
        let [mapped] = output.arguments() else {
            return None;
        };
        if !parts.iter().all(|part| matches!(part, StringPart::Text(_)))
            || !matches!(output.target(), UnitCallTarget::External(_))
            || !output.prints_line()
            || output.receiver().is_some()
            || output.aborts()
            || output.return_type() != unit_ty
            || mapped.mode() != ParameterMode::Borrow
            || mapped.parameter_index() != 0
            || mapped.argument_index() != 0
            || mapped.crosses_thread()
            || mapped.parameter_type() != typed.types().builtin(BuiltinType::String)?
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || !inputs.owned.call_argument_completed(arg)
            || typed.expression_falls_through(call) != Some(true)
            || [
                guarded.outer(),
                proof.control(),
                proof.call(),
                column.call(),
                guarded.output(),
            ]
            .iter()
            .any(|id| typed.expression_falls_through(*id) != Some(true))
        {
            return None;
        }
    }
    let sentinel = proof.ordinary()?;
    if !matches!(sentinel.target(),UnitDropTarget::Named(root) if root==guarded.roots()[1])
        || sentinel.value_origin()!=guarded.origins()[1] || sentinel.point()!=physical.edge.point
        || inputs.owned.drops().iter().filter(|drop|matches!(drop.target(),UnitDropTarget::Named(root) if guarded.roots().contains(&root) || third.is_some_and(|col| col.birth().0==root))).copied().ne([sentinel]) {return None;}
    Some(())
}
