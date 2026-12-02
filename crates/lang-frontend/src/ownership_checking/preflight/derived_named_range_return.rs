//! A paired Return authority issued only from actual owned Unit rows.
use super::*;
use crate::type_checking::{IterationProvider, UnitStatementId};

/// Both derived Range bindings, their real terminal iteration, and one owner.
#[derive(Clone, Copy, Debug)]
pub struct DerivedNamedRangeReturn {
    statement: UnitStatementId,
    source: UnitExpressionId,
    body: UnitStatementId,
    jump: UnitExpressionId,
    bindings: [UnitSymbolId; 2],
    scopes: [UnitStatementId; 2],
    owner: UnitSymbolId,
    delivery: (UnitExpressionId, UnitExpressionId),
    element: UnitSymbolId,
    guard: Option<(UnitExpressionId, UnitExpressionId)>,
}

impl DerivedNamedRangeReturn {
    /// Require the qualified identities from the independently recognized source shape.
    pub fn element_for(
        self,
        source: UnitExpressionId,
        body: UnitStatementId,
        jump: UnitExpressionId,
        bindings: [UnitSymbolId; 2],
        scopes: [UnitStatementId; 2],
        delivery: (UnitExpressionId, UnitExpressionId),
    ) -> Option<UnitSymbolId> {
        (self.source == source
            && self.body == body
            && self.jump == jump
            && self.bindings == bindings
            && self.scopes == scopes
            && self.delivery == delivery)
            .then_some(self.element)
    }

    /// The exact authored comparison on this already-certified bare Return.
    /// Matching only a jump does not authorize another If or condition.
    pub fn exact_return_guard(
        self,
        control: UnitExpressionId,
        condition: UnitExpressionId,
        jump: UnitExpressionId,
    ) -> bool {
        self.jump == jump && self.guard == Some((control, condition))
    }

    /// Actual loop, child/parent in retirement order, single backing, and element.
    pub fn retirement(
        self,
    ) -> (
        UnitStatementId,
        [UnitSymbolId; 2],
        UnitSymbolId,
        UnitSymbolId,
    ) {
        (self.statement, self.bindings, self.owner, self.element)
    }
}

pub(super) fn certify(
    owned: &CompilationUnitOwnership,
) -> HashMap<UnitStatementId, DerivedNamedRangeReturn> {
    use UnitIterationCleanupAction as Action;
    use UnitIterationExitKind as Exit;
    if !owned.diagnostics().is_empty() || !owned.deferred().is_empty() {
        return HashMap::new();
    }
    let mut plans = HashMap::new();
    for plan in owned.iterations() {
        if plan.descriptor().provider() == IterationProvider::RangeView
            && plan
                .exits()
                .iter()
                .any(|exit| matches!(exit.kind(), Exit::Return(_)))
        {
            insert_unique(&mut plans, plan.descriptor().statement(), plan);
        }
    }
    if plans.is_empty() {
        return HashMap::new();
    }
    let mut bindings = HashMap::new();
    let mut by_point = HashMap::<_, Vec<_>>::new();
    let mut by_binding = HashMap::<_, Vec<_>>::new();
    let mut shared = HashMap::new();
    let mut drops = HashMap::new();
    let mut moves = HashMap::new();
    for fact in owned.borrow_results().bindings() {
        insert_unique(&mut bindings, fact.binding(), fact);
    }
    for fact in owned.borrow_results().ends() {
        by_point
            .entry(fact.point())
            .or_default()
            .push(fact.binding());
        by_binding
            .entry(fact.binding())
            .or_default()
            .push(fact.point());
    }
    for fact in owned.loans() {
        insert_unique(&mut shared, (fact.call(), fact.argument()), fact);
    }
    for fact in owned.drops() {
        if let UnitDropTarget::Named(root) = fact.target() {
            insert_unique(&mut drops, root, fact);
        }
    }
    for fact in owned.value_deliveries() {
        if fact.kind() == UnitValueDeliveryKind::Move
            && let Some(place) = fact.place()
        {
            insert_unique(&mut moves, place.root(), fact);
        }
    }
    plans
        .into_iter()
        .filter_map(|(statement, plan)| {
            let plan = plan?;
            let unit = statement.source_unit();
            if plan.source_access() != UnitIterationSourceAccess::Shared {
                return None;
            }
            let UnitLoanTarget::Place(source_place) = plan.source()? else {
                return None;
            };
            let [element] = plan.bindings() else {
                return None;
            };
            let [returned, backedge, exhaustion] = plan.exits() else {
                return None;
            };
            let (Exit::Return(jump), UnitDropPoint::AfterStatement(body)) =
                (returned.kind(), backedge.point())
            else {
                return None;
            };
            let source = plan.descriptor().source();
            let early = UnitDropPoint::ControlTransfer(jump);
            let [child, parent] = by_point.get(&early)?.as_slice() else {
                return None;
            };
            let [child, parent] = [*child, *parent];
            if child == parent
                || !source_place.is_root()
                || source_place.root() != child
                || [child, parent, element.symbol()]
                    .into_iter()
                    .any(|id| id.source_unit() != unit)
                || [jump, source]
                    .into_iter()
                    .any(|id| id.source_unit() != unit)
                || body.source_unit() != unit
                || element.kind() != OwnershipBindingKind::Shared
                || returned.point() != early
                || backedge.kind() != Exit::Fallthrough
                || exhaustion.kind() != Exit::Exhaustion
                || exhaustion.point() != UnitDropPoint::LoopExit(statement)
            {
                return None;
            }
            let capture = |binding| {
                let row = bindings.get(&binding).copied().flatten()?;
                let [first, last] = by_binding.get(&binding)?.as_slice() else {
                    return None;
                };
                let normal = match (*first, *last) {
                    (p, UnitDropPoint::AfterStatement(scope))
                    | (UnitDropPoint::AfterStatement(scope), p)
                        if p == early && scope.source_unit() == unit =>
                    {
                        scope
                    }
                    _ => return None,
                };
                let key = row.source_loan()?;
                let loan = shared
                    .get(&(key.call(), key.argument()))
                    .copied()
                    .flatten()?;
                (row.storage() == BorrowBindingStorage::NewRangeDescriptor
                    && row.parent().is_none()
                    && row.upstream_range_source().is_none()
                    && key.call() == row.initializer()
                    && key.call().source_unit() == unit
                    && key.argument().source_unit() == unit
                    && loan.kind() == LoanKind::Shared
                    && loan.target() == row.origin())
                .then_some((row.origin(), normal, key))
            };
            let (UnitLoanTarget::Place(root), child_scope, child_loan) = capture(child)? else {
                return None;
            };
            let (UnitLoanTarget::Place(parent_root), parent_scope, parent_loan) = capture(parent)?
            else {
                return None;
            };
            let owner = root.root();
            if !root.is_root()
                || owner.source_unit() != unit
                || parent_root != root
                || child_loan == parent_loan
                || child_scope == parent_scope
                || child_scope == body
                || parent_scope == body
            {
                return None;
            }
            let drop = drops.get(&owner).copied().flatten()?;
            let moved = moves.get(&owner).copied().flatten()?;
            let [end_binding, end_element] = [
                Action::EndBinding {
                    statement,
                    symbol: element.symbol(),
                },
                Action::EndElement(statement),
            ];
            if drop.point() != early
                || moved.call().source_unit() != unit
                || moved.argument().source_unit() != unit
                || !moved.place().is_some_and(|place| place.is_root())
                || backedge.actions() != [end_binding.clone(), end_element.clone()]
                || exhaustion.actions()
                    != [
                        Action::FinishProvider(statement),
                        Action::EndSource(statement),
                    ]
                || returned.actions()
                    != [
                        end_binding,
                        end_element,
                        Action::FinishProvider(statement),
                        Action::EndSource(statement),
                        Action::Drop(*drop),
                    ]
            {
                return None;
            }
            Some((
                statement,
                DerivedNamedRangeReturn {
                    statement,
                    source,
                    body,
                    jump,
                    bindings: [child, parent],
                    scopes: [child_scope, parent_scope],
                    owner,
                    delivery: (moved.call(), moved.argument()),
                    element: element.symbol(),
                    guard: plan.named_range_transfer_guard().and_then(
                        |(control, condition, transfer)| {
                            (transfer == NamedRangeLoopTransfer::Return(jump)
                                && control.source_unit() == unit
                                && condition.source_unit() == unit
                                && control != condition
                                && condition != jump
                                && control != jump)
                                .then_some((control, condition))
                        },
                    ),
                },
            ))
        })
        .collect()
}
