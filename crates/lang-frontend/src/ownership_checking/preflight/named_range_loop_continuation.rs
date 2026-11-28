//! Sealed continuation proof from checked Unit plans, never a replacement facts provider.
use super::*;
use crate::{
    source::Span,
    type_checking::{IterationProvider, UnitStatementId},
};

/// The checked lifetime envelope for one shared named Range and its exact loop.
/// The consumer must still independently match the control and observer calls.
#[derive(Clone, Copy, Debug)]
pub struct NamedRangeLoopContinuation {
    binding: UnitSymbolId,
    source: UnitExpressionId,
    body: UnitStatementId,
    enclosing: UnitStatementId,
    owner_operand: Span,
    tail_continue: Option<UnitExpressionId>,
}

impl NamedRangeLoopContinuation {
    /// Match the complete qualified shape and certify the owner's actual later move.
    pub fn matches(
        self,
        binding: UnitSymbolId,
        source: UnitExpressionId,
        body: UnitStatementId,
        enclosing: UnitStatementId,
        enclosing_span: Span,
        tail_continue: Option<UnitExpressionId>,
    ) -> bool {
        self.binding == binding
            && self.source == source
            && self.body == body
            && self.enclosing == enclosing
            && self.tail_continue == tail_continue
            && self.owner_operand.source_id() == enclosing_span.source_id()
            && self.owner_operand.start() > enclosing_span.end()
    }
}

pub(super) fn certify(
    owned: &CompilationUnitOwnership,
) -> HashMap<UnitStatementId, NamedRangeLoopContinuation> {
    use UnitIterationCleanupAction as Action;
    use UnitIterationExitKind as Exit;
    if !owned.diagnostics().is_empty() || !owned.deferred().is_empty() {
        return HashMap::new();
    }
    let mut plans = HashMap::new();
    for plan in owned.iterations() {
        let d = plan.descriptor();
        insert_unique(&mut plans, d.statement(), plan);
    }
    if plans.is_empty() {
        return HashMap::new();
    }
    let mut bindings = HashMap::new();
    let mut ends = HashMap::new();
    let mut moves = HashMap::new();
    let mut drops = HashSet::new();
    for fact in owned.borrow_results().bindings() {
        insert_unique(&mut bindings, fact.binding(), fact);
    }
    for end in owned.borrow_results().ends() {
        insert_unique(&mut ends, end.binding(), end.point());
    }
    for move_ in owned.value_deliveries() {
        if move_.kind() == UnitValueDeliveryKind::Move
            && let Some(place) = move_.place()
        {
            insert_unique(&mut moves, place.root(), move_);
        }
    }
    for fact in owned.drops() {
        if let UnitDropTarget::Named(symbol) = fact.target() {
            drops.insert(symbol);
        }
    }
    plans
        .into_iter()
        .filter_map(|(statement, plan)| {
            let plan = plan?;
            let unit = statement.source_unit();
            if plan.descriptor().provider() != IterationProvider::RangeView
                || plan.descriptor().source().source_unit() != unit
                || plan.source_access() != UnitIterationSourceAccess::Shared
            {
                return None;
            }
            let UnitLoanTarget::Place(source) = plan.source()? else {
                return None;
            };
            if !source.is_root() || source.root().source_unit() != unit {
                return None;
            }
            let fact = bindings.get(&source.root()).copied().flatten()?;
            if fact.storage() != BorrowBindingStorage::NewRangeDescriptor
                || fact.initializer().source_unit() != unit
                || fact.parent().is_some()
                || fact.upstream_range_source().is_some()
                || fact.source_loan().is_none()
            {
                return None;
            }
            let UnitLoanTarget::Place(root) = fact.origin() else {
                return None;
            };
            if !root.is_root() || root.root().source_unit() != unit || drops.contains(&root.root())
            {
                return None;
            }
            let [element] = plan.bindings() else {
                return None;
            };
            let end_element = [
                Action::EndBinding {
                    statement,
                    symbol: element.symbol(),
                },
                Action::EndElement(statement),
            ];
            let (backedge, exhaustion, tail_continue) = match plan.exits() {
                [backedge, exhaustion] => (backedge, exhaustion, None),
                [transfer, backedge, exhaustion] => {
                    let Exit::Continue(jump) = transfer.kind() else {
                        return None;
                    };
                    if jump.source_unit() != unit
                        || transfer.point() != UnitDropPoint::ControlTransfer(jump)
                        || transfer.actions() != end_element
                    {
                        return None;
                    }
                    (backedge, exhaustion, Some(jump))
                }
                _ => return None,
            };
            let UnitDropPoint::AfterStatement(body) = backedge.point() else {
                return None;
            };
            let UnitDropPoint::AfterStatement(enclosing) =
                ends.get(&fact.binding()).copied().flatten()?
            else {
                return None;
            };
            let owner_move = moves.get(&root.root()).copied().flatten()?;
            (element.kind() == OwnershipBindingKind::Shared
                && element.symbol().source_unit() == unit
                && body.source_unit() == unit
                && enclosing.source_unit() == unit
                && body != enclosing
                && backedge.kind() == Exit::Fallthrough
                && backedge.actions() == end_element
                && exhaustion.kind() == Exit::Exhaustion
                && exhaustion.point() == UnitDropPoint::LoopExit(statement)
                && exhaustion.actions()
                    == [
                        Action::FinishProvider(statement),
                        Action::EndSource(statement),
                    ]
                && owner_move.call().source_unit() == unit
                && owner_move.argument().source_unit() == unit
                && owner_move.place().is_some_and(|place| place.is_root()))
            .then_some((
                statement,
                NamedRangeLoopContinuation {
                    binding: fact.binding(),
                    source: plan.descriptor().source(),
                    body,
                    enclosing,
                    owner_operand: owner_move.span(),
                    tail_continue,
                },
            ))
        })
        .collect()
}
