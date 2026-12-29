//! Authenticate a sealed guarded receipt against the actual source registry.
//! This is an identity check, not a second ownership analysis.
use super::super::{CompilationUnitOwnership, PreparedPartialResource};
use crate::{
    name_resolution::{
        SourceUnitInput, SymbolKind, UnitReferenceTarget, UnitSymbolId,
        ValidatedCompilationUnitNames,
    },
    parser::{Expression, FunctionBody, FunctionForm, Item, NameMarker, Statement, VariableKind},
    type_checking::{CompilationUnitTypes, UnitExpressionId, UnitItemId, UnitStatementId},
};

pub(super) fn source_matches(
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &CompilationUnitOwnership,
    caller: UnitItemId,
    proof: &PreparedPartialResource,
) -> bool {
    check(inputs, names, typed, owned, caller, proof).is_some()
}

fn check(
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &CompilationUnitOwnership,
    caller: UnitItemId,
    proof: &PreparedPartialResource,
) -> Option<()> {
    let row = proof.guarded_complementary()?;
    let unit = caller.source_unit();
    let source = names.names().index().source_units().get(unit.index())?;
    if source.id() != unit
        || row
            .origins()
            .iter()
            .any(|span| span.source_id() != source.source_id())
    {
        return None;
    }
    let mut matches = inputs
        .iter()
        .filter(|input| input.source_id() == source.source_id());
    let parsed = matches.next()?.parsed();
    if matches.next().is_some() || !parsed.roots().contains(&caller.item()) {
        return None;
    }
    let ast = parsed.ast();
    let callable = ast.items().get(caller.item()).ok()?.span();
    // Keep the guarded proof exclusive *for its own authored callable*.
    // Other functions can have ordinary callback or mixed-loop facts; an
    // identity in the same source but invalid AST also cannot authorize this lane.
    let inside = |span: crate::source::Span| {
        span.source_id() == callable.source_id()
            && span.start() >= callable.start()
            && span.end() <= callable.end()
    };
    let expression_conflicts = |id: &UnitExpressionId| {
        id.source_unit() == unit
            && !matches!(ast.expressions().get(id.expression()), Ok(node) if !inside(node.span()))
    };
    let statement_conflicts = |id: &crate::type_checking::UnitStatementId| {
        id.source_unit() == unit
            && !matches!(ast.statements().get(id.statement()), Ok(node) if !inside(node.span()))
    };
    if owned
        .map_callback_choices
        .keys()
        .chain(owned.guarded_capture_layouts.keys())
        .chain(owned.thin_owned_deliveries.keys())
        .chain(owned.pending_owned_aborts.keys())
        .any(expression_conflicts)
        || owned
            .mixed_owned_breaks
            .keys()
            .chain(owned.mixed_owned_wrappers.keys())
            .chain(owned.alternative_terminals.keys())
            .any(statement_conflicts)
    {
        return None;
    }

    if row.third_sibling().is_some() {
        return super::guarded_third::published_matches(
            inputs,
            names.names(),
            typed,
            owned,
            caller,
            proof,
        );
    }
    let Item::Function {
        parameters,
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                ..
            },
        ..
    } = ast.items().get(caller.item()).ok()?.payload()
    else {
        return None;
    };
    let [a, b] = parameters.as_slice() else {
        return None;
    };
    let resolution = names.names().source_units().get(unit.index())?.resolution();
    let symbol_at = |name: NameMarker, kind: SymbolKind| {
        let NameMarker::Present(span) = name else {
            return None;
        };
        let mut rows = resolution
            .symbols()
            .iter()
            .filter(|r| r.span() == span && r.kind() == kind && !r.is_synthetic());
        let row = rows.next()?;
        rows.next()
            .is_none()
            .then_some(UnitSymbolId::new(unit, row.id()))
    };
    if [
        symbol_at(a.name, SymbolKind::ValueParameter)?,
        symbol_at(b.name, SymbolKind::ValueParameter)?,
    ] != row.selectors()
    {
        return None;
    }
    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    let [a, b, c, guard, output, returned] = elements.as_slice() else {
        return None;
    };
    for (i, statement) in [*a, *b, *c].into_iter().enumerate() {
        let Statement::LocalVariable { declaration } =
            ast.statements().get(statement).ok()?.payload()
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
        if symbol_at(*name, SymbolKind::Variable)? != row.roots()[i]
            || *name != NameMarker::Present(row.origins()[i])
            || UnitExpressionId::new(unit, *initializer) != row.formations()[i]
        {
            return None;
        }
    }
    let expr = |statement| {
        let Statement::Expression { expression } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        Some(UnitExpressionId::new(unit, *expression))
    };
    let arm = |statement| {
        let Statement::ControlBody { elements } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let [only] = elements.as_slice() else {
            return None;
        };
        expr(*only)
    };
    if expr(*guard)? != row.outer()
        || expr(*output)? != row.output()
        || expr(*returned)? != proof.returned()
    {
        return None;
    }
    let Expression::If {
        condition,
        then_branch,
        else_branch,
        ..
    } = ast
        .expressions()
        .get(row.outer().expression())
        .ok()?
        .payload()
    else {
        return None;
    };
    if UnitExpressionId::new(unit, *condition) != row.conditions()[0]
        || arm(*then_branch)? != proof.control()
        || else_branch.map(|id| UnitStatementId::new(unit, id)) != row.false_arm()
    {
        return None;
    }
    if let Some(branch) = else_branch {
        let Statement::ControlBody { elements } = ast.statements().get(*branch).ok()?.payload()
        else {
            return None;
        };
        match (elements.as_slice(), row.false_local()) {
            ([], None) => {}
            ([binding, printed], Some((root, formation, origin, output))) => {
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
                    || symbol_at(*name, SymbolKind::Variable)? != root
                    || UnitExpressionId::new(unit, *initializer) != formation
                    || expr(*printed)? != output
                {
                    return None;
                }
                // The same actual two ordinary cleanup rows that the planner
                // observed must still exist, in order, at source-qualified points.
                let Expression::Call { arguments, .. } =
                    ast.expressions().get(output.expression()).ok()?.payload()
                else {
                    return None;
                };
                let [argument] = arguments.as_slice() else {
                    return None;
                };
                let literal = ast.expressions().get(argument.value).ok()?;
                if argument.named_prefix.is_some()
                    || argument.mode_marker.is_some()
                    || !matches!(literal.payload(), Expression::String { parts, .. }
                        if parts.iter().all(|part| matches!(part, crate::parser::StringPart::Text(_))))
                    || !inside(literal.span())
                {
                    return None;
                }
                use crate::ownership_checking::{UnitDropPoint, UnitDropTarget};
                let call_return = UnitDropPoint::CallReturn(output);
                let lexical_exit =
                    UnitDropPoint::AfterStatement(UnitStatementId::new(unit, *branch));
                let temporary =
                    UnitDropTarget::Temporary(UnitExpressionId::new(unit, argument.value));
                let named = UnitDropTarget::Named(root);
                let arm_span = ast.statements().get(*branch).ok()?.span();
                let actual = owned.drops().iter().copied().filter(|drop| {
                    let at = drop.value_origin();
                    drop.point() == call_return
                        || drop.point() == lexical_exit
                        || drop.target() == temporary
                        || drop.target() == named
                        || (at.source_id() == arm_span.source_id()
                            && at.start() >= arm_span.start()
                            && at.end() <= arm_span.end())
                });
                if !actual
                    .map(|drop| {
                        (
                            drop.point(),
                            drop.target(),
                            drop.value_origin(),
                            drop.is_conditional_temporary(),
                        )
                    })
                    .eq([
                        (call_return, temporary, literal.span(), false),
                        (lexical_exit, named, origin, false),
                    ])
                {
                    return None;
                }
            }
            _ => return None,
        }
    } else if row.false_local().is_some() {
        return None;
    }
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(other),
        ..
    } = ast
        .expressions()
        .get(proof.control().expression())
        .ok()?
        .payload()
    else {
        return None;
    };
    if UnitExpressionId::new(unit, *condition) != row.conditions()[1]
        || arm(*then_branch)? != proof.call()
        || arm(*other)? != proof.additional_column()?.call()
    {
        return None;
    }
    for (condition, symbol) in row.conditions().into_iter().zip(row.selectors()) {
        let node = ast.expressions().get(condition.expression()).ok()?;
        if !matches!(node.payload(), Expression::Name)
            || !matches!(names.names().references_at(unit,node.span()),[reference] if reference.target()==&UnitReferenceTarget::Symbol(symbol))
        {
            return None;
        }
    }
    Some(())
}
