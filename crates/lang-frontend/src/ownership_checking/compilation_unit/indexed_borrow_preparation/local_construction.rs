//! Retain only planner rows for the exact fresh List owner's constructor tree.
use std::collections::BTreeSet;

use super::{
    CompilationUnitTypes, IndexedBorrowPreparation, UnitConstructionOwnershipPlan, UnitDropTarget,
    UnitExpressionId, UnitLoanTarget,
};
use crate::{
    name_resolution::{CompilationUnitNames, SymbolKind},
    parser::{
        Expression, FunctionBody, FunctionForm, Item, NameMarker, ParsedFile, Statement, StringPart,
    },
    type_checking::{ContainerConstructionKind, ParameterMode, SequentialContainerKind},
};

pub(super) fn collect(
    prepared: &IndexedBorrowPreparation,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    planner: &[UnitConstructionOwnershipPlan],
) -> Option<Vec<UnitConstructionOwnershipPlan>> {
    let unit = prepared.caller().source_unit();
    if names.index().source_units().get(unit.index())?.source_id() != parsed.source_id() {
        return None;
    }
    let UnitLoanTarget::Place(place) = prepared.caller_binding().origin() else {
        return None;
    };
    let root = place.root();
    if !place.is_root()
        || root.source_unit() != unit
        || prepared.source_owner_drop()?.target() != UnitDropTarget::Named(root)
    {
        return None;
    }
    let symbol = names
        .source_units()
        .get(unit.index())?
        .resolution()
        .symbols()
        .get(root.symbol().index())?;
    if symbol.kind() != SymbolKind::Variable {
        return None;
    }
    let ast = parsed.ast();
    let Item::Function {
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                ..
            },
        ..
    } = ast.items().get(prepared.caller().item()).ok()?.payload()
    else {
        return None;
    };
    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    let mut roots = elements.iter().filter_map(|stmt| {
        let Statement::LocalVariable { declaration } = ast.statements().get(*stmt).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            name: NameMarker::Present(name),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        (*name == symbol.span()).then_some(*initializer)
    });
    let initializer = roots.next()?;
    let qualify = |expr| UnitExpressionId::new(unit, expr);
    let descriptor = typed.container_construction(qualify(initializer))?;
    if roots.next().is_some()
        || descriptor.kind() != ContainerConstructionKind::ListForm
        || descriptor.container() != SequentialContainerKind::List
        || Some(descriptor.container_type()) != typed.symbol_type(root)
        || typed.expression_falls_through(qualify(initializer)) != Some(true)
    {
        return None;
    }
    let Expression::Call { arguments, .. } = ast.expressions().get(initializer).ok()?.payload()
    else {
        return None;
    };
    if descriptor.parameter_modes().len() != arguments.len()
        || !descriptor
            .parameter_modes()
            .iter()
            .all(|m| *m == ParameterMode::Value)
    {
        return None;
    }
    let mut work = Vec::new();
    for argument in arguments.iter().rev() {
        if argument.named_prefix.is_some() || argument.mode_marker.is_some() {
            return None;
        }
        work.push((argument.value, false));
    }
    let mut visited = BTreeSet::new();
    let mut rows = Vec::new();
    while let Some((expr, children_done)) = work.pop() {
        let id = qualify(expr);
        if !children_done
            && (!visited.insert(id)
                || visited.len() > 64
                || typed.expression_falls_through(id) != Some(true))
        {
            return None;
        }
        match ast.expressions().get(expr).ok()?.payload() {
            Expression::Literal(_) => {}
            Expression::String { parts }
                if parts.iter().all(|part| matches!(part, StringPart::Text(_))) => {}
            Expression::Group { expression } => work.push((*expression, false)),
            Expression::Call { arguments, .. } if !children_done => {
                work.push((expr, true));
                work.extend(
                    arguments
                        .iter()
                        .rev()
                        .map(|argument| (argument.value, false)),
                );
            }
            Expression::Call { arguments, .. } => {
                let descriptor = typed.construction(id)?;
                let mut matching = planner.iter().filter(|row| row.construction() == id);
                let row = matching.next()?;
                if matching.next().is_some()
                    || row.target() != descriptor.target()
                    || row.terminating_operand().is_some()
                    || typed.expression_type(id) != Some(descriptor.result_type())
                    || descriptor.arguments().len() != arguments.len()
                    || row.deliveries().len() != arguments.len()
                    || row.root_obligation().is_some_and(|obligation| {
                        obligation.construction() != id
                            || obligation.result_type() != descriptor.result_type()
                    })
                {
                    return None;
                }
                let mut mapped = descriptor.arguments().iter().collect::<Vec<_>>();
                mapped.sort_by_key(|fact| fact.evaluation_index());
                for (order, ((delivery, mapping), argument)) in row
                    .deliveries()
                    .iter()
                    .zip(mapped)
                    .zip(arguments)
                    .enumerate()
                {
                    if delivery.construction() != id
                        || delivery.argument() != qualify(argument.value)
                        || delivery.argument() != mapping.argument()
                        || delivery.evaluation_index() != order
                        || mapping.evaluation_index() != order
                        || delivery.parameter_index() != mapping.parameter_index()
                        || delivery.parameter_symbol() != mapping.parameter_symbol()
                    {
                        return None;
                    }
                }
                rows.push(row.clone());
            }
            _ => return None,
        }
    }
    Some(rows)
}
