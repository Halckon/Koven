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
    owner_call: UnitExpressionId,
    owner_argument: UnitExpressionId,
    element: UnitSymbolId,
    transfer: Option<NamedRangeLoopTransfer<UnitExpressionId>>,
    transfer_guard: Option<(
        UnitExpressionId,
        UnitExpressionId,
        NamedRangeLoopTransfer<UnitExpressionId>,
    )>,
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
            && self.transfer == tail_continue.map(NamedRangeLoopTransfer::Continue)
            && self.owner_operand.source_id() == enclosing_span.source_id()
            && self.owner_operand.start() > enclosing_span.end()
    }

    /// Match the first sequential provider, including a still-local Break
    /// when present. Its element and source expire, not the named descriptor.
    pub fn preceding_provider_element(
        self,
        binding: UnitSymbolId,
        source: UnitExpressionId,
        body: UnitStatementId,
        enclosing: UnitStatementId,
        enclosing_span: Span,
        break_: Option<UnitExpressionId>,
    ) -> Option<UnitSymbolId> {
        (self.binding == binding
            && self.source == source
            && self.body == body
            && self.enclosing == enclosing
            && self.transfer == break_.map(NamedRangeLoopTransfer::Break)
            && self.owner_operand.source_id() == enclosing_span.source_id()
            && self.owner_operand.start() > enclosing_span.end())
        .then_some(self.element)
    }

    /// The source-qualified comparison actually checked for this loop's
    /// Break or Continue; available only after the final edge cleanup is certified.
    pub fn exact_transfer_guard(
        self,
        control: UnitExpressionId,
        condition: UnitExpressionId,
        transfer: NamedRangeLoopTransfer<UnitExpressionId>,
    ) -> bool {
        self.transfer_guard == Some((control, condition, transfer))
            && self.transfer == Some(transfer)
    }

    /// Verify one exact derived-descriptor loop jump and actual later owning
    /// delivery. Syntax and the two separately acquired descriptors must
    /// still be independently checked by the consumer.
    #[expect(clippy::too_many_arguments, reason = "match all qualified identities")]
    pub fn jump_element(
        self,
        binding: UnitSymbolId,
        source: UnitExpressionId,
        body: UnitStatementId,
        enclosing: UnitStatementId,
        transfer: NamedRangeLoopTransfer<UnitExpressionId>,
        owner_call: UnitExpressionId,
        owner_operand: UnitExpressionId,
    ) -> Option<UnitSymbolId> {
        (self.binding == binding
            && self.source == source
            && self.body == body
            && self.enclosing == enclosing
            && matches!(
                transfer,
                NamedRangeLoopTransfer::Break(_) | NamedRangeLoopTransfer::Continue(_)
            )
            && self.transfer == Some(transfer)
            && self.owner_call == owner_call
            && self.owner_argument == owner_operand)
            .then_some(self.element)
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
    // Index once for all candidate loops: a source-loan key is not proof
    // unless the actual Unit recorded exactly one shared loan for it.
    let mut loans = HashMap::new();
    for loan in owned.loans() {
        insert_unique(&mut loans, (loan.call(), loan.argument()), loan);
    }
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
            {
                return None;
            }
            let source_loan = fact.source_loan()?;
            let checked = loans
                .get(&(source_loan.call(), source_loan.argument()))
                .copied()
                .flatten()?;
            if source_loan.call() != fact.initializer()
                || source_loan.argument().source_unit() != unit
                || checked.kind() != LoanKind::Shared
                || checked.target() != fact.origin()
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
            let (backedge, exhaustion, transfer) = match plan.exits() {
                [backedge, exhaustion] => (backedge, exhaustion, None),
                [transfer, backedge, exhaustion] => {
                    let verified = match transfer.kind() {
                        Exit::Continue(jump) if transfer.actions() == end_element => {
                            NamedRangeLoopTransfer::Continue(jump)
                        }
                        Exit::Break(jump)
                            if transfer.actions()
                                == [
                                    end_element[0].clone(),
                                    end_element[1].clone(),
                                    Action::FinishProvider(statement),
                                    Action::EndSource(statement),
                                ] =>
                        {
                            NamedRangeLoopTransfer::Break(jump)
                        }
                        _ => return None,
                    };
                    let (NamedRangeLoopTransfer::Continue(jump)
                    | NamedRangeLoopTransfer::Break(jump)) = verified
                    else {
                        return None;
                    };
                    if jump.source_unit() != unit
                        || transfer.point() != UnitDropPoint::ControlTransfer(jump)
                    {
                        return None;
                    }
                    (backedge, exhaustion, Some(verified))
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
                    owner_call: owner_move.call(),
                    owner_argument: owner_move.argument(),
                    element: element.symbol(),
                    transfer,
                    transfer_guard: plan.named_range_transfer_guard().filter(
                        |&(control, condition, exact)| {
                            let (NamedRangeLoopTransfer::Continue(jump)
                            | NamedRangeLoopTransfer::Break(jump)) = exact
                            else {
                                return false;
                            };
                            transfer == Some(exact)
                                && [control, condition, jump]
                                    .iter()
                                    .all(|id| id.source_unit() == unit)
                                && control != condition
                                && condition != jump
                                && control != jump
                        },
                    ),
                },
            ))
        })
        .collect()
}
