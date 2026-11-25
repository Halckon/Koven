//! Move real pending source tokens across inner return; do not reconstruct ends from facts.
use super::{DropPlanner, PlannerDropPoint, ValueState};
use crate::{
    ast::ExpressionId,
    name_resolution::SymbolKind,
    ownership_checking::{
        LoanKind, OwnershipBindingKind, UnitBorrowCallTransportFact,
        UnitIterationCleanupAction as Action, UnitLoanFact, UnitLoanTarget,
    },
    type_checking::{CallableResultSource, UnitCallTarget, UnitExpressionId},
};
use std::collections::BTreeMap;

type ConsumerUse = crate::ownership_checking::BorrowCallUseFact<
    UnitExpressionId,
    crate::name_resolution::UnitSymbolId,
    UnitLoanTarget,
    crate::ownership_checking::UnitDropPoint,
>;
pub(super) type ConsumerUses<'a> = BTreeMap<UnitExpressionId, Vec<&'a ConsumerUse>>;

#[derive(Clone, Debug)]
pub(super) struct PendingTransport {
    consumer: UnitExpressionId,
    argument: UnitExpressionId,
    source: UnitLoanFact,
    transfer: Option<super::action_source::ActionHandle>,
}

// Observation metadata must never change the old semantic branch-merge equivalence.
impl PartialEq for PendingTransport {
    fn eq(&self, other: &Self) -> bool {
        self.consumer == other.consumer
            && self.argument == other.argument
            && self.source == other.source
    }
}
impl Eq for PendingTransport {}
impl PendingTransport {
    pub(super) fn reconcile_transfer(&mut self, alternatives: &[Self]) {
        for other in alternatives.iter().filter(|other| *other == self) {
            let same = self
                .transfer
                .as_ref()
                .zip(other.transfer.as_ref())
                .is_some_and(|(left, right)| left.same_record(right));
            if !same {
                self.transfer = None;
                break;
            }
        }
    }
}

impl DropPlanner<'_, '_> {
    pub(super) fn transport_borrow_call_source(
        &mut self,
        id: ExpressionId,
        state: &mut ValueState,
    ) {
        let source_call = self.checker.unit_expression(id);
        let Some(call) = self.checker.typed.call(source_call) else {
            return;
        };
        if call.receiver().is_some()
            || !matches!(call.target(), UnitCallTarget::Declaration(_))
            || !matches!(call.result_source(), CallableResultSource::Borrow(_))
        {
            return;
        }
        let checker = self.checker;
        let uses = checker.borrow_results.call_uses();
        if uses.is_empty() {
            return;
        }
        let by_producer = self.borrow_consumer_uses.get_or_init(|| {
            let mut index = ConsumerUses::new();
            // Checker rollback is complete. Preserve the original order and all
            // occurrences; the actual pending source still grants each transfer.
            for fact in uses {
                #[cfg(test)]
                super::super::borrow_call_use::return_argument_probe::record_registration_work(3);
                if fact.expression().source_unit() == checker.source_unit
                    && fact.end_point()
                        == crate::ownership_checking::UnitDropPoint::CallReturn(fact.call())
                {
                    index.entry(fact.expression()).or_default().push(fact);
                }
            }
            index
        });
        let Some(uses) = by_producer.get(&source_call) else {
            return;
        };
        for &use_fact in uses {
            #[cfg(test)]
            super::super::borrow_call_use::return_argument_probe::record_registration_work(3);
            let Some(consumer) = self.checker.typed.call(use_fact.call()) else {
                continue;
            };
            if consumer.receiver().is_some()
                || !matches!(
                    consumer.target(),
                    UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
                )
                || consumer.result_source() != CallableResultSource::Owned
            {
                continue;
            }
            let checked_entry_owner = self
                .checker
                .return_borrow_candidates
                .contains_key(&(use_fact.call(), use_fact.argument()));
            let source = use_fact.source_loan();
            let Some(index) =
                state
                    .pending_loans
                    .iter()
                    .position(|super::model::PendingLoan(action, _, _)| {
                        matches!(action, Action::EndCallLoan(loan)
                    if loan.call() == source.call()
                    && loan.argument() == source.argument()
                    && loan.target() == use_fact.origin()
                    && (self.observes_borrow_auxiliary(loan, state)
                        || checked_entry_owner && self.is_live_return_handoff_parameter(loan, state)))
                    })
            else {
                continue;
            };
            // This is the exact token that the call-local retain would otherwise discard.
            // Move it, rather than copying a checker descriptor into a claimed end event.
            let super::model::PendingLoan(Action::EndCallLoan(source), _, acquisition) =
                state.pending_loans.remove(index)
            else {
                unreachable!("matched actual source token")
            };
            let transfer = self.iteration_actions.transfer_consumer(
                &source,
                use_fact.call(),
                use_fact.argument(),
                acquisition,
            );
            state.borrow_call_transports.push(PendingTransport {
                consumer: use_fact.call(),
                argument: use_fact.argument(),
                transfer: Some(transfer),
                source,
            });
        }
    }

    /// Consume the transferred source only when the matching outer token
    /// is removed on the recorded early return.
    /// Do not publish it as a normal consumer retirement or producer prefix end.
    pub(super) fn take_early_return_transport(
        &self,
        point: super::PlannerDropPoint,
        consumer: &UnitLoanFact,
        state: &mut ValueState,
    ) -> Option<UnitLoanFact> {
        let super::PlannerDropPoint::ControlTransfer(exit) = point else {
            return None;
        };
        if consumer.kind() != LoanKind::Shared
            || self
                .checker
                .return_borrow_candidates
                .get(&(consumer.call(), consumer.argument()))
                .is_none_or(|&(_, returned, _)| returned != exit)
        {
            return None;
        }
        let mut candidates =
            state
                .borrow_call_transports
                .iter()
                .enumerate()
                .filter(|(_, pending)| {
                    pending.consumer == consumer.call()
                        && pending.argument == consumer.argument()
                        && pending.source.target() == consumer.target()
                });
        let (row, _) = candidates.next()?;
        if candidates.next().is_some() {
            return None;
        }
        Some(state.borrow_call_transports.remove(row).source)
    }

    /// Seal the exact, already performed exit independently of observation handles.
    /// Operands are validated against the normal retirement of the same transaction.
    pub(super) fn return_borrow_retirements(
        &self,
    ) -> Vec<crate::ownership_checking::compilation_unit::loan::ReturnBorrowRetirement> {
        let candidates = &self.checker.return_borrow_candidates;
        if candidates.is_empty() {
            return Vec::new();
        }
        let mut transactions = BTreeMap::new();
        for transaction in self.iteration_actions.consumer_transports() {
            let [consumer, _] = transaction.ended_loans();
            let key = (consumer.call(), consumer.argument());
            if candidates.contains_key(&key) {
                transactions
                    .entry(key)
                    .and_modify(|previous| *previous = None)
                    .or_insert(Some(transaction));
            }
        }

        // One planner belongs to one source. Preserve the original action ordinal
        // while collecting only the terminal exits nominated by these candidates.
        let mut actions: BTreeMap<_, Vec<_>> = candidates
            .values()
            .map(|&(_, exit, _)| (exit.index(), Vec::new()))
            .collect();
        for (ordinal, (point, action)) in self.iteration_actions.iter().enumerate() {
            if let PlannerDropPoint::ControlTransfer(exit) = point
                && let Some(records) = actions.get_mut(&exit.index())
            {
                records.push((ordinal, action));
            }
        }
        candidates
            .iter()
            .filter_map(|(key, &(control, exit, normal_tail))| {
                let transaction = transactions.get(key)?.as_ref()?;
                self.seal_return_borrow_retirement(
                    control,
                    exit,
                    normal_tail,
                    transaction,
                    actions.get(&exit.index())?,
                )
            })
            .collect()
    }

    fn seal_return_borrow_retirement(
        &self,
        control: ExpressionId,
        exit: ExpressionId,
        normal_tail: Option<ExpressionId>,
        transaction: &UnitBorrowCallTransportFact,
        actions: &[(usize, &Action)],
    ) -> Option<crate::ownership_checking::compilation_unit::loan::ReturnBorrowRetirement> {
        use crate::ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitLoanTarget,
            compilation_unit::loan::ReturnBorrowRetirement,
        };
        let exit = self.checker.unit_expression(exit);
        let [consumer, source] = transaction.ended_loans();
        let UnitLoanTarget::Place(place) = source.target() else {
            return None;
        };
        if !place.is_root()
            || consumer.target() != source.target()
            || consumer.kind() != LoanKind::Shared
            || source.kind() != LoanKind::Shared
        {
            return None;
        }
        let mut child = None;
        let mut parent = None;
        let mut release = None;
        for &(ordinal, action) in actions {
            match action {
                Action::EndCallLoan(loan) if loan == consumer => {
                    if child.replace(ordinal).is_some() {
                        return None;
                    }
                }
                Action::EndCallLoan(loan) if loan == source => {
                    if parent.replace(ordinal).is_some() {
                        return None;
                    }
                }
                Action::Drop(fact)
                    if fact.target() == UnitDropTarget::Named(place.root())
                        && release.replace((ordinal, *fact)).is_some() =>
                {
                    return None;
                }
                _ => {}
            }
        }
        let (Some(child), Some(parent), Some((released, owner_drop))) = (child, parent, release)
        else {
            return None;
        };
        if child >= parent
            || parent >= released
            || owner_drop.point() != UnitDropPoint::ControlTransfer(exit)
        {
            return None;
        }
        Some(ReturnBorrowRetirement {
            control: self.checker.unit_expression(control),
            exit,
            normal_tail: normal_tail.map(|exit| self.checker.unit_expression(exit)),
            consumer: consumer.clone(),
            source: source.clone(),
            owner_drop,
        })
    }

    // The bounded return caller may transport a value received at entry.
    // Keep this tied to the real pending loan and the unreplaced entry owner;
    // the general local auxiliary observations stay unchanged.
    fn is_live_return_handoff_parameter(&self, loan: &UnitLoanFact, state: &ValueState) -> bool {
        let UnitLoanTarget::Place(place) = loan.target() else {
            return false;
        };
        let root = place.root();
        loan.kind() == LoanKind::Shared
            && place.is_root()
            && self.checker.symbol_kind(root) == Some(SymbolKind::ValueParameter)
            && self
                .checker
                .bindings
                .get(&root)
                .is_some_and(|binding| binding.kind() == OwnershipBindingKind::Owned)
            && self.is_observable_owned_loan_root(root)
            && self
                .checker
                .place(loan.argument().expression())
                .is_ok_and(|actual| actual.as_ref() == Some(place))
            && state.position(root).is_some_and(|index| {
                let owner = &state.values[index];
                owner.scope_depth == 0 && owner.origin == owner.declaration
            })
    }

    pub(super) fn finish_borrow_call_transports(
        &mut self,
        id: ExpressionId,
        state: &mut ValueState,
    ) {
        let call = self.checker.unit_expression(id);
        // Only normal completion reaches here. Consume actual outer tokens in the
        // same reverse-operand order as ordinary pending retirement.
        for index in (0..state.pending_loans.len()).rev() {
            let Action::EndCallLoan(consumer) = &state.pending_loans[index].0 else {
                continue;
            };
            if consumer.call() != call || consumer.kind() != LoanKind::Shared {
                continue;
            }
            let Some(transport_index) = state.borrow_call_transports.iter().position(|pending| {
                pending.consumer == call
                    && pending.argument == consumer.argument()
                    && pending.source.target() == consumer.target()
            }) else {
                continue;
            };
            let super::model::PendingLoan(Action::EndCallLoan(consumer), _, acquisition) =
                state.pending_loans.remove(index)
            else {
                unreachable!("matched actual consumer token")
            };
            let PendingTransport {
                source, transfer, ..
            } = state.borrow_call_transports.remove(transport_index);
            // The consumer retires first, then releases its transported ancestor.
            // This side product does not add iteration/native cleanup actions.
            self.iteration_actions.retire_consumer(
                transfer,
                UnitBorrowCallTransportFact { source, consumer },
                acquisition,
            );
        }
    }
}

#[cfg(test)]
mod tests;
