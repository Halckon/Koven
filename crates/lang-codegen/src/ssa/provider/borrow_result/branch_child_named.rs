//! Named counterpart of the anonymous child. No authority from fact order.
use super::*;
use lang_frontend::{
    ast::StatementId,
    parser::{Expression, FunctionBody, FunctionForm, Item, ParsedFile, Statement},
};
use std::collections::{BTreeSet, HashMap, HashSet};

pub(super) type Authorities = HashMap<UnitSymbolId, Option<UnitExpressionId>>;

pub(super) fn prepare<'a>(
    mut indexes: ScopeIndexes<'a>,
    files: &[&ParsedFile],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &'a dyn UnitPreflightFacts,
) -> ScopeIndexes<'a> {
    let bindings = owned.borrow_results().bindings();
    // A named pair requires two real descriptor rows tied to one original root.
    // Avoid opening syntax or constructing more indexes for sources without them.
    let mut roots = HashSet::new();
    let mut possible_sources = HashSet::new();
    for binding in bindings {
        if binding.storage() == BorrowBindingStorage::NewRangeDescriptor
            && binding.parent().is_none()
            && binding.source_loan().is_some()
            && let UnitLoanTarget::Place(place) = binding.origin()
            && place.is_root()
            && !roots.insert((binding.marker_span().source_id(), place.root()))
        {
            possible_sources.insert(binding.marker_span().source_id());
        }
    }
    if possible_sources.is_empty() {
        return indexes;
    }
    let binding_at_marker = |marker| {
        indexes
            .markers
            .get_or_init(|| lexical_marker::LexicalMarkers::build(bindings))
            .ordinal(marker)
            .and_then(|i| bindings.get(i))
    };
    let ends_at = |binding: UnitSymbolId, stmt| {
        indexes
            .ends
            .get_or_init(|| lexical_end::LexicalEnds::build(owned.borrow_results().ends()))
            .ends_at(
                binding,
                UnitDropPoint::AfterStatement(UnitStatementId::new(binding.source_unit(), stmt)),
            )
    };
    for file in files
        .iter()
        .filter(|file| possible_sources.contains(&file.source_id()))
    {
        let ast = file.ast();
        let marker = |statement| local_if::binding_marker(file, statement);
        let read_statement = |statement| match ast.statements().get(statement).ok()?.payload() {
            Statement::Expression { expression } => Some(*expression),
            _ => None,
        };
        let find = |scope: StatementId| {
            let Statement::Block { elements } = ast.statements().get(scope).ok()?.payload() else {
                return None;
            };
            let [parent, stmt, _] = elements.as_slice() else {
                return None;
            };
            let parent = binding_at_marker(marker(*parent)?)?;
            let control = read_statement(*stmt)?;
            let Expression::If {
                then_branch,
                else_branch: Some(_),
                ..
            } = ast.expressions().get(control).ok()?.payload()
            else {
                return None;
            };
            let Statement::ControlBody { elements } =
                ast.statements().get(*then_branch).ok()?.payload()
            else {
                return None;
            };
            let [child, _] = elements.as_slice() else {
                return None;
            };
            let child = binding_at_marker(marker(*child)?)?;
            if !ends_at(parent.binding(), scope) || !ends_at(child.binding(), *then_branch) {
                return None;
            }
            branch_child::admitted(
                file,
                names,
                typed,
                indexes
                    .branch_children
                    .get_or_init(|| branch_child::Index::build(names, owned)),
                parent,
                (scope, control),
                Some(branch_child::Named {
                    binding: child,
                    arm: *then_branch,
                }),
            )?;
            Some((parent.binding(), child.binding(), control))
        };
        // Only a direct lexical block in a function body, not one in a loop,
        // lambda, or another control arm. Walk each eligible file's roots once.
        let scopes = ast
            .items()
            .iter()
            .filter_map(|(_, item)| {
                let Item::Function {
                    form:
                        FunctionForm::ImplicitUnitBlock(body)
                        | FunctionForm::Explicit {
                            body: FunctionBody::Block(body),
                            ..
                        },
                    ..
                } = item.payload()
                else {
                    return None;
                };
                let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload()
                else {
                    return None;
                };
                Some(elements.iter().copied())
            })
            .flatten();
        for scope in scopes {
            if let Some((parent, child, control)) = find(scope) {
                for member in [parent, child] {
                    indexes
                        .named_branches
                        .entry(member)
                        .and_modify(|old| *old = None)
                        .or_insert(Some(UnitExpressionId::new(member.source_unit(), control)));
                }
            }
        }
    }
    indexes
}

pub(super) fn allow(
    indexes: Option<&ScopeIndexes<'_>>,
    binding: UnitSymbolId,
    controls: &mut Option<BTreeSet<usize>>,
) {
    if let (Some(indexes), Some(controls)) = (indexes, controls)
        && let Some(control) = indexes.named_branches.get(&binding).copied().flatten()
    {
        controls.insert(control.expression().index());
    }
}
