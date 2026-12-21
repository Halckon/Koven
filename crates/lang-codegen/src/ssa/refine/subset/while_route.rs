//! Per-callable index for while constructs that still need mixed-loop qualification.
use super::{Checker, RefineInputs};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::ScopeKind,
    parser::{Expression, Statement},
    type_checking::{UnitExpressionId, UnitStatementId},
};
use std::collections::BTreeMap;

/// The condition is still evaluated normally. A checked body consisting of
/// a single bare return has no backedge, even when the condition is true.
fn conditional_returning_while(
    inputs: &RefineInputs<'_>,
    condition: ExpressionId,
    body: StatementId,
) -> bool {
    let ast = inputs.parsed.ast();
    if !ast
        .expressions()
        .get(condition)
        .is_ok_and(|node| matches!(node.payload(), Expression::If { .. }))
    {
        return false;
    }
    let Ok(node) = ast.statements().get(body) else {
        return false;
    };
    let Statement::Block { elements } = node.payload() else {
        return false;
    };
    let [statement] = elements.as_slice() else {
        return false;
    };
    let Ok(node) = ast.statements().get(*statement) else {
        return false;
    };
    let Statement::Expression { expression } = *node.payload() else {
        return false;
    };
    ast.expressions()
        .get(expression)
        .is_ok_and(|node| matches!(node.payload(), Expression::Return { value: None, .. }))
        && inputs
            .typed
            .expression_falls_through(UnitExpressionId::new(inputs.source_unit, expression))
            == Some(false)
}

fn index_while_scopes(inputs: &RefineInputs<'_>) -> Option<BTreeMap<(usize, usize), bool>> {
    let names = inputs
        .names
        .names()
        .source_units()
        .get(inputs.source_unit.index())?;
    let mut while_spans: BTreeMap<_, _> = inputs
        .parsed
        .ast()
        .statements()
        .iter()
        .filter_map(|(statement, node)| {
            let span = node.span();
            let Statement::While {
                condition, body, ..
            } = *node.payload()
            else {
                return None;
            };
            Some((
                (span.start(), span.end()),
                !conditional_returning_while(inputs, condition, body)
                    && !inputs.typed.constructor_while_returns(
                        UnitStatementId::new(inputs.source_unit, statement),
                        UnitExpressionId::new(inputs.source_unit, condition),
                        UnitStatementId::new(inputs.source_unit, body),
                        None,
                    ),
            ))
        })
        .collect();
    let scopes = names.resolution().scopes();
    let mut callable_by_scope = Vec::with_capacity(scopes.len());
    let mut has_while = BTreeMap::new();
    for scope in scopes {
        let key = scope.span().map(|span| (span.start(), span.end()));
        let callable = if matches!(scope.kind(), ScopeKind::Function | ScopeKind::Lambda) {
            let key = key?;
            has_while.insert(key, false);
            Some(key)
        } else if let Some(parent) = scope.parent() {
            // Name resolution assigns the parent before entering a child.
            *callable_by_scope.get(parent.index())?
        } else {
            None
        };
        callable_by_scope.push(callable);
        if scope.kind() == ScopeKind::Loop
            && let Some(repeats) = key.and_then(|key| while_spans.remove(&key))
        {
            *has_while.get_mut(&callable?)? |= repeats;
        }
    }
    // Preserve the conservative route if the AST and lexical scope facts disagree.
    while_spans.is_empty().then_some(has_while)
}

impl Checker<'_, '_> {
    pub(super) fn scope_has_potentially_repeating_while(&self) -> bool {
        let Some(owner) = self.inputs.scope_span() else {
            return true;
        };
        self.inputs
            .while_scopes
            .0
            .get_or_init(|| index_while_scopes(self.inputs))
            .as_ref()
            .and_then(|scopes| scopes.get(&(owner.start(), owner.end())))
            .copied()
            .unwrap_or(true)
    }
}
