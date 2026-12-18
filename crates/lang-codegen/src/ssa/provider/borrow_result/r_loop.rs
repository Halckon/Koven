use super::ScopeIndexes;
use crate::ssa::unit_lower::{
    CompilationUnitTypes, Expression, Item, ParsedFile, Statement, UnitDropPoint, UnitExpressionId,
    UnitStatementId, UnitSymbolId, span_contains,
};
use lang_frontend::ownership_checking::{
    BorrowBindingFact, BorrowBindingStorage, UnitLoanTarget, UnitPreflightFacts,
};

/// Admits a loop-body `borrow val` binding (Guide v0.95 R-loop, SPEC-1022) only when
/// frontend ownership facts prove it is established inside a non-Map loop and every
/// published `BorrowBindingEndFact` terminates within that enclosing loop.
/// Legacy `no-carry` and `fresh_list_body_borrows` shapes keep their dedicated gates.
pub(super) fn is_proven_r_loop_binding<'facts>(
    file: &ParsedFile,
    typed: &CompilationUnitTypes,
    owned: &'facts dyn UnitPreflightFacts,
    fact: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
    scope_indexes: &ScopeIndexes<'facts>,
) -> bool {
    if owned.is_experimental_two_source_handoff()
        || fact.storage() != BorrowBindingStorage::BorrowedStorage
        || !matches!(fact.origin(), UnitLoanTarget::Place(place) if place.as_field_path().is_some())
    {
        return false;
    }
    let symbol = fact.binding();
    if owned.no_carry_loops().iter().any(|p| p.binding() == symbol)
        || crate::ssa::borrow_result_support::branch_no_carry::pairs(owned)
            .any(|p| p.arms().iter().any(|a| a.binding() == symbol))
        || scope_indexes
            .fresh_list_borrows
            .get_or_init(|| owned.fresh_list_body_borrows())
            .contains_key(&symbol)
    {
        return false;
    }
    let marker = fact.marker_span();
    let enclosing_callable = file
        .ast()
        .items()
        .iter()
        .filter(|(_, node)| matches!(node.payload(), Item::Function { .. }))
        .map(|(_, node)| node.span())
        .chain(
            file.ast()
                .expressions()
                .iter()
                .filter(|(_, node)| matches!(node.payload(), Expression::Lambda { .. }))
                .map(|(_, node)| node.span()),
        )
        .filter(|candidate| span_contains(*candidate, marker))
        .min_by_key(|candidate| candidate.end() - candidate.start());
    let Some(callable_span) = enclosing_callable else {
        return false;
    };
    let innermost_loop = file
        .ast()
        .statements()
        .iter()
        .filter(|(_, node)| {
            matches!(
                node.payload(),
                Statement::While { .. } | Statement::Loop { .. } | Statement::For { .. }
            ) && span_contains(callable_span, node.span())
                && span_contains(node.span(), marker)
        })
        .min_by_key(|(_, node)| node.span().end() - node.span().start());
    let Some((loop_stmt, loop_node)) = innermost_loop else {
        return false;
    };
    let source_unit = symbol.source_unit();
    if matches!(loop_node.payload(), Statement::For { .. })
        && typed
            .map_iteration(UnitStatementId::new(source_unit, loop_stmt))
            .is_some()
    {
        return false;
    }
    let loop_span = loop_node.span();
    let mut has_end = false;
    for end in owned
        .borrow_results()
        .ends()
        .iter()
        .filter(|end| end.binding() == symbol)
    {
        has_end = true;
        let end_span = match end.point() {
            UnitDropPoint::AfterStatement(stmt) if stmt.source_unit() == source_unit => file
                .ast()
                .statements()
                .get(stmt.statement())
                .ok()
                .map(|n| n.span()),
            UnitDropPoint::ControlTransfer(expr) if expr.source_unit() == source_unit => file
                .ast()
                .expressions()
                .get(expr.expression())
                .ok()
                .map(|n| n.span()),
            _ => None,
        };
        if !end_span.is_some_and(|span| span_contains(loop_span, span)) {
            return false;
        }
    }
    has_end
}
