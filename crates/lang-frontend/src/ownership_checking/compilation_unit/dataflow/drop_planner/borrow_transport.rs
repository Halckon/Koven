//! Move real pending source tokens across inner return; do not reconstruct ends from facts.
#[cfg(test)]
use super::super::borrow_call_use::return_argument_shape::pair::work::{Lane, visit};
use super::{DropPlanner, PlannerDropPoint, ValueState};
use crate::ownership_checking::{
    UnitReceiverOwnershipFact, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
};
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
mod singleton_prefix;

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
    member: Option<NormalMemberTransport>,
}

// Observation metadata must never change the old semantic branch-merge equivalence.
impl PartialEq for PendingTransport {
    fn eq(&self, other: &Self) -> bool {
        if self.member != other.member {
            return false;
        }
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

/// Concrete normal retirement before an optional receiver end has been observed.
pub(super) struct NormalBorrowRetirement {
    transfer: Option<super::action_source::ActionHandle>,
    transaction: UnitBorrowCallTransportFact,
    acquisition: Option<super::action_source::ActionHandle>,
}

impl NormalBorrowRetirement {
    fn publish(self, planner: &mut DropPlanner<'_, '_>) {
        planner.iteration_actions.retire_consumer(
            self.transfer,
            self.transaction,
            self.acquisition,
        );
    }
}

/// Exact planner-owned authorization before the List source is removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct NormalMemberTransport {
    receiver: UnitReceiverOwnershipFact,
    source: UnitLoanFact,
    operand: UnitExpressionId,
}

/// Real tokens retired by the same normal member call, not a repackaged global observation.
pub(super) struct NormalMemberRetirement {
    pub(super) arguments: NormalBorrowRetirement,
    pub(super) receiver: UnitReceiverOwnershipFact,
}

fn unique_slot(mut slots: impl Iterator<Item = usize>) -> Option<usize> {
    let found = slots.next()?;
    slots.next().is_none().then_some(found)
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
            let member = self
                .checker
                .normal_member_receivers
                .get(&(use_fact.call(), use_fact.argument()))
                .and_then(Option::as_ref)
                .and_then(|receiver| {
                    self.qualify_normal_member_transport(use_fact, receiver, state)
                });
            let scoped_member = member.is_some();
            let singleton = consumer.receiver().is_some()
                && self
                    .checker
                    .return_borrow_candidates
                    .contains_key(&(use_fact.call(), use_fact.argument()))
                && self
                    .checker
                    .singleton_borrow_prefix(use_fact.call(), use_fact.argument())
                    .is_some()
                && self.is_named_singleton_prefix(consumer, use_fact.call());
            if (consumer.receiver().is_some() && !scoped_member && !singleton)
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
            if member.as_ref().is_some_and(|(slot, _)| *slot != index) {
                continue;
            }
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
                member: member.map(|(_, permit)| permit),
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
        for (ordinal, transaction) in self
            .iteration_actions
            .consumer_transports()
            .into_iter()
            .enumerate()
        {
            #[cfg(test)]
            visit(Lane::NormalRow);
            let [consumer, _] = transaction.ended_loans();
            let key = (consumer.call(), consumer.argument());
            if candidates.contains_key(&key) {
                transactions
                    .entry(key)
                    .and_modify(|previous| *previous = None)
                    .or_insert(Some((ordinal, transaction)));
            }
        }

        // One planner belongs to one source. Preserve the original action ordinal
        // while collecting only the terminal exits nominated by these candidates.
        let mut actions: BTreeMap<_, Vec<_>> = candidates
            .values()
            .map(|&(_, exit, _)| (exit.index(), Vec::new()))
            .collect();
        for (ordinal, (point, action)) in self.iteration_actions.iter().enumerate() {
            #[cfg(test)]
            visit(Lane::CleanupRow);
            if let PlannerDropPoint::ControlTransfer(exit) = point
                && let Some(records) = actions.get_mut(&exit.index())
            {
                records.push((ordinal, action));
            }
        }
        let mut sealed = Vec::new();
        for (&(call, operand), &(control, exit, tail)) in candidates {
            if let Some(pair) = self.checker.list_return_pair(call) {
                // Never publish a singleton from a jointly authorized call.
                if operand != pair.operands[0]
                    || control != pair.control
                    || exit != pair.exit
                    || tail.is_some()
                {
                    continue;
                }
                let Some(&(other_control, other_exit, other_tail)) =
                    candidates.get(&(call, pair.operands[1]))
                else {
                    continue;
                };
                if (other_control, other_exit, other_tail) != (control, exit, tail) {
                    continue;
                }
                let ((left_order, left), (right_order, right)) = match (
                    transactions.get(&(call, operand)).and_then(Option::as_ref),
                    transactions
                        .get(&(call, pair.operands[1]))
                        .and_then(Option::as_ref),
                ) {
                    (Some(left), Some(right)) if right.0 < left.0 => (left, right),
                    _ => continue,
                };
                let Some(actual) = actions.get(&exit.index()) else {
                    continue;
                };
                let (Some(mut first), Some(mut second)) = (
                    self.seal_return_borrow_retirement(control, exit, None, left, actual),
                    self.seal_return_borrow_retirement(control, exit, None, right, actual),
                ) else {
                    continue;
                };
                if !Self::check_joint_list_return(
                    &first,
                    &second,
                    [right, left],
                    actual,
                    pair.drop_roots,
                ) {
                    continue;
                }
                debug_assert!(right_order < left_order);
                first.peer = Some(second.ended_loans()[1].call());
                second.peer = Some(first.ended_loans()[1].call());
                sealed.extend([first, second]);
                continue;
            }
            let Some((_, transaction)) =
                transactions.get(&(call, operand)).and_then(Option::as_ref)
            else {
                continue;
            };
            let Some(actual) = actions.get(&exit.index()) else {
                continue;
            };
            if let Some(proof) =
                self.seal_return_borrow_retirement(control, exit, tail, transaction, actual)
            {
                sealed.push(proof);
            }
        }
        sealed
    }

    fn check_joint_list_return(
        first: &crate::ownership_checking::ReturnBorrowRetirement,
        second: &crate::ownership_checking::ReturnBorrowRetirement,
        normal: [&UnitBorrowCallTransportFact; 2],
        actions: &[(usize, &Action)],
        drop_roots: [crate::name_resolution::UnitSymbolId; 2],
    ) -> bool {
        use crate::ownership_checking::UnitDropTarget;
        let [first_child, first_source] = first.ended_loans();
        let [second_child, second_source] = second.ended_loans();
        let [normal_second, normal_first] = normal;
        if first_child.call() != second_child.call()
            || first.control() != second.control()
            || first.exit() != second.exit()
            || [
                first_child.call(),
                first_child.argument(),
                second_child.argument(),
                first_source.call(),
                second_source.call(),
                first.control(),
                first.exit(),
            ]
            .iter()
            .any(|id| id.source_unit() != first_child.call().source_unit())
            || first_child.argument() != first_source.call()
            || second_child.argument() != second_source.call()
            || first_child.argument() == second_child.argument()
            || first_source.target() == second_source.target()
            || first.owner_drop().target() == second.owner_drop().target()
            || first.member_receiver().is_some()
            || second.member_receiver().is_some()
            || normal_first.ended_loans() != [first_child, first_source]
            || normal_second.ended_loans() != [second_child, second_source]
            || normal_first.member_receiver().is_some()
            || normal_second.member_receiver().is_some()
            || normal_first.member_scalar().is_some()
            || normal_second.member_scalar().is_some()
            || actions.windows(2).any(|pair| pair[0].0 >= pair[1].0)
        {
            return false;
        }
        let mut ends = Vec::new();
        let mut drops = Vec::new();
        for &(ordinal, action) in actions {
            #[cfg(test)]
            visit(Lane::JointTerminalRow);
            match action {
                Action::EndCallLoan(loan) => ends.push((ordinal, loan)),
                Action::Drop(drop) => drops.push((ordinal, drop)),
                _ => return false,
            }
        }
        let [(cy, y), (sy, ys), (cx, x), (sx, xs)] = ends.as_slice() else {
            return false;
        };
        let [(early_at, early), (late_at, late)] = drops.as_slice() else {
            return false;
        };
        if [early.target(), late.target()] != drop_roots.map(UnitDropTarget::Named) {
            return false;
        }
        let (dx, dy) = if *early == first.owner_drop() && *late == second.owner_drop() {
            (early_at, late_at)
        } else if *early == second.owner_drop() && *late == first.owner_drop() {
            (late_at, early_at)
        } else {
            return false;
        };
        [*y, *ys, *x, *xs] == [second_child, second_source, first_child, first_source]
            && cy < sy
            && sy < cx
            && cx < sx
            && sy < dy
            && sx < dx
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
        let expected_receiver = transaction.member_receiver();
        let normal_scalar = transaction.member_scalar();
        if normal_scalar.is_some_and(|loan| {
            expected_receiver.is_none()
                || loan.call() != consumer.call()
                || loan.argument() != self.checker.unit_expression(control)
                || loan.kind() != LoanKind::Shared
                || !self.member_scalar_target(
                    consumer.call(),
                    consumer.argument(),
                    loan.argument(),
                    loan,
                )
        }) {
            return None;
        }

        if let Some(receiver) = expected_receiver {
            let UnitReceiverOwnershipTarget::Place(reader) = receiver.target() else {
                return None;
            };
            let typed = self.checker.typed.call(consumer.call())?.receiver()?;
            if receiver.call() != consumer.call()
                || receiver.call().source_unit() != exit.source_unit()
                || !reader.is_root()
                || reader.root() == place.root()
                || receiver.kind() != UnitReceiverOwnershipKind::SharedLoan
                || receiver.is_receiver_reservation()
                || receiver.activation_point().is_some()
                || receiver.source() != typed.origin()
                || receiver.receiver_type() != typed.ty()
                || typed.mode() != crate::type_checking::ParameterMode::Borrow
                || self.checker.symbol_kind(reader.root()) != Some(SymbolKind::ValueParameter)
                || !self
                    .checker
                    .bindings
                    .get(&reader.root())
                    .is_some_and(|binding| binding.kind() == OwnershipBindingKind::Shared)
            {
                return None;
            }
        }
        let singleton = expected_receiver.is_none()
            && self
                .checker
                .singleton_borrow_prefix(consumer.call(), consumer.argument())
                .is_some();
        let mut singleton_receiver = if singleton {
            if normal_tail.is_some() {
                return None;
            }
            Some(
                self.seal_singleton_borrow_prefix(
                    consumer.call(),
                    consumer.argument(),
                    control,
                    exit,
                    transaction,
                    actions,
                )?
                .receiver,
            )
        } else {
            None
        };
        let mut member_early_end = None;
        let mut child = None;
        let mut parent = None;
        let mut release = None;
        for &(ordinal, action) in actions {
            #[cfg(test)]
            visit(Lane::FragmentTerminalRow);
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
                // This loan is formed only if the argument finishes. An early end
                // of the same qualified temporary invalidates both halves of the seal.
                Action::EndCallLoan(actual)
                    if normal_scalar.is_some_and(|scalar| {
                        actual.call() == scalar.call() && actual.argument() == scalar.argument()
                    }) =>
                {
                    return None;
                }
                Action::EndReceiverLoan(actual) if actual.call() == consumer.call() => {
                    // The actual ControlTransfer stream, not the normal receipt, supplies
                    // the early receiver token. Same-call mismatches/duplicates poison.
                    if singleton_receiver.is_some_and(|expected| expected == actual) {
                        singleton_receiver = None;
                        continue;
                    }
                    if Some(actual) != expected_receiver
                        || member_early_end.replace((ordinal, actual)).is_some()
                    {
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
        if singleton_receiver.is_some()
            || child >= parent
            || parent >= released
            || match (expected_receiver, member_early_end) {
                (None, None) => false,
                (Some(_), Some((receiver, _))) => !(parent < receiver && receiver < released),
                _ => true,
            }
            || owner_drop.point() != UnitDropPoint::ControlTransfer(exit)
        {
            return None;
        }
        let member_guard = self
            .checker
            .member_return_guards
            .get(&(consumer.call(), consumer.argument()))
            .copied();
        if let Some(guard) = member_guard {
            let crate::parser::Expression::If { condition, .. } = self
                .checker
                .parsed
                .ast()
                .expressions()
                .get(control)
                .ok()?
                .payload()
            else {
                return None;
            };
            if member_early_end.is_none() || guard != self.checker.unit_expression(*condition) {
                return None;
            }
        }
        Some(ReturnBorrowRetirement {
            control: self.checker.unit_expression(control),
            exit,
            normal_tail: normal_tail.map(|exit| self.checker.unit_expression(exit)),
            consumer: consumer.clone(),
            source: source.clone(),
            member_receiver: member_early_end.map(|(_, actual)| actual.clone()),
            member_guard,
            owner_drop,
            peer: None,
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

    /// Called only with the receiver that the checker authenticated for this invocation.
    /// Match both concrete pending rows before taking or registering any source handle.
    pub(super) fn qualify_normal_member_transport(
        &self,
        use_fact: &ConsumerUse,
        expected: &UnitReceiverOwnershipFact,
        state: &ValueState,
    ) -> Option<(usize, NormalMemberTransport)> {
        use crate::type_checking::{ParameterMode, UnitCallReceiverOrigin};
        let call = use_fact.call();
        let source = use_fact.source_loan();
        let typed = self.checker.typed.call(call)?;
        let receiver = typed.receiver()?;
        let UnitCallReceiverOrigin::Expression(operand) = expected.source() else {
            return None;
        };
        let UnitReceiverOwnershipTarget::Place(reader) = expected.target() else {
            return None;
        };
        let UnitLoanTarget::Place(list) = use_fact.origin() else {
            return None;
        };
        let arg = typed.arguments().first()?;
        let member_return = self
            .checker
            .return_borrow_candidates
            .contains_key(&(call, use_fact.argument()));
        if typed.arguments().len() != 1 && !member_return {
            return None;
        }
        if use_fact.end_point() != crate::ownership_checking::UnitDropPoint::CallReturn(call)
            || [
                call,
                source.call(),
                source.argument(),
                use_fact.argument(),
                operand,
            ]
            .iter()
            .any(|id| id.source_unit() != self.checker.source_unit)
            || use_fact.expression() != source.call()
            || expected.call() != call
            || expected.source() != receiver.origin()
            || expected.receiver_type() != receiver.ty()
            || receiver.mode() != ParameterMode::Borrow
            || expected.kind() != UnitReceiverOwnershipKind::SharedLoan
            || expected.is_receiver_reservation()
            || expected.activation_point().is_some()
            || !reader.is_root()
            || !list.is_root()
            || reader.root() == list.root()
            || self.checker.symbol_kind(reader.root()) != Some(SymbolKind::ValueParameter)
            || !self
                .checker
                .bindings
                .get(&reader.root())
                .is_some_and(|binding| binding.kind() == OwnershipBindingKind::Shared)
            || self
                .checker
                .place(operand.expression())
                .ok()
                .flatten()
                .as_ref()
                != Some(reader)
            || arg.mode() != ParameterMode::Borrow
            || arg.argument_index() != 0
            || arg.parameter_index() != 0
            || arg.crosses_thread()
        {
            return None;
        }
        let rows = &state.pending_loans;
        let receiver_slot = unique_slot(rows.iter().enumerate().filter_map(|(i, row)| {
            matches!(&row.0, Action::EndReceiverLoan(actual) if actual.call() == call).then_some(i)
        }))?;
        let Action::EndReceiverLoan(actual) = &rows[receiver_slot].0 else {
            return None;
        };
        if actual != expected {
            return None;
        }
        let source_slot = unique_slot(rows.iter().enumerate().filter_map(|(i, row)| {
            matches!(&row.0, Action::EndCallLoan(actual)
                if actual.call() == source.call() && actual.argument() == source.argument())
            .then_some(i)
        }))?;
        let Action::EndCallLoan(source) = &rows[source_slot].0 else {
            return None;
        };
        if receiver_slot >= source_slot
            || source.target() != use_fact.origin()
            || !self.observes_borrow_auxiliary(source, state)
        {
            return None;
        }
        Some((
            source_slot,
            NormalMemberTransport {
                receiver: actual.clone(),
                source: source.clone(),
                operand: use_fact.argument(),
            },
        ))
    }

    /// Consume the normal receiver only through the actual normal pending drain.
    /// No adoption of a normal/global receiver projection and no fake transfer handle.
    pub(super) fn finish_normal_member_retirement(
        &mut self,
        id: ExpressionId,
        permit: NormalMemberTransport,
        state: &mut ValueState,
    ) -> Option<NormalMemberRetirement> {
        let call = self.checker.unit_expression(id);
        if call != permit.receiver.call() {
            return None;
        }
        let receiver_slot = unique_slot(state.pending_loans.iter().enumerate().filter_map(
            |(i, row)| {
                matches!(&row.0, Action::EndReceiverLoan(actual) if actual.call() == call)
                    .then_some(i)
            },
        ))?;
        let Action::EndReceiverLoan(actual) = &state.pending_loans[receiver_slot].0 else {
            return None;
        };
        if *actual != permit.receiver {
            return None;
        }
        let scalar_slot = self.normal_member_scalar_slot(call, permit.operand, state)?;
        if scalar_slot.is_some_and(|slot| slot <= receiver_slot) {
            return None;
        }
        let child_slot = unique_slot(state.pending_loans.iter().enumerate().filter_map(
            |(i, row)| {
                (Some(i) != scalar_slot
                    && matches!(&row.0, Action::EndCallLoan(actual) if actual.call() == call))
                .then_some(i)
            },
        ))?;
        if scalar_slot.is_some_and(|slot| slot <= child_slot) {
            return None;
        }
        let Action::EndCallLoan(child) = &state.pending_loans[child_slot].0 else {
            return None;
        };
        if receiver_slot >= child_slot
            || child.argument() != permit.operand
            || child.kind() != LoanKind::Shared
            || child.target() != permit.source.target()
        {
            return None;
        }
        let transport = unique_slot(state.borrow_call_transports.iter().enumerate().filter_map(
            |(i, pending)| {
                (pending.consumer == call && pending.argument == permit.operand).then_some(i)
            },
        ))?;
        let transport = &state.borrow_call_transports[transport];
        if transport.source != permit.source || transport.transfer.is_none() {
            return None;
        }

        // The scalar is later than the List child; remove its actual token first,
        // so the original receiver/child indices and pending List handoff stay valid.
        let scalar = if let Some(slot) = scalar_slot {
            let super::model::PendingLoan(Action::EndCallLoan(loan), _, _) =
                state.pending_loans.remove(slot)
            else {
                unreachable!("checked actual scalar token");
            };
            Some(loan)
        } else {
            None
        };
        let mut arguments = Self::take_normal_borrow_retirement(call, child_slot, state)?;
        arguments.transaction.member_scalar = scalar;
        let mut removed = None;
        self.finish_call_pending_loans(id, state, |actual| {
            if actual == &permit.receiver {
                removed = Some(actual.clone());
            }
        });
        Some(NormalMemberRetirement {
            arguments,
            receiver: removed?,
        })
    }

    /// Only an already matched argument-return candidate can carry a fourth
    /// normal token. None means the existing owner/scalar-free contract.
    fn normal_member_scalar_slot(
        &self,
        call: UnitExpressionId,
        list: UnitExpressionId,
        state: &ValueState,
    ) -> Option<Option<usize>> {
        use crate::type_checking::{BuiltinType, ParameterMode, UnitTypeKind};
        let typed = self.checker.typed.call(call)?;
        let [_, scalar] = typed.arguments() else {
            return Some(None);
        };
        if scalar.mode() == ParameterMode::Value {
            return Some(None);
        }
        let &(control, returned, normal_tail) =
            self.checker.return_borrow_candidates.get(&(call, list))?;
        let operand = self.checker.unit_expression(control);
        if scalar.mode() != ParameterMode::Borrow
            || scalar.argument_index() != 1
            || scalar.parameter_index() != 1
            || scalar.crosses_thread()
            || self.checker.typed.types().get(scalar.parameter_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            || self.checker.typed.expression_type(operand) != Some(scalar.parameter_type())
            || normal_tail.is_some()
            || !self
                .checker
                .parsed
                .ast()
                .expressions()
                .get(returned)
                .is_ok_and(|node| {
                    matches!(
                        node.payload(),
                        crate::parser::Expression::Return { value: None, .. }
                    )
                })
        {
            return None;
        }
        let slot = unique_slot(state.pending_loans.iter().enumerate().filter_map(
            |(index, row)| {
                matches!(&row.0, Action::EndCallLoan(loan)
                if loan.call() == call && loan.argument() == operand)
                .then_some(index)
            },
        ))?;
        let Action::EndCallLoan(actual) = &state.pending_loans[slot].0 else {
            return None;
        };
        (actual.kind() == LoanKind::Shared
            && self.member_scalar_target(call, list, operand, actual))
        .then_some(Some(slot))
    }

    fn member_scalar_target(
        &self,
        call: UnitExpressionId,
        list: UnitExpressionId,
        control: UnitExpressionId,
        row: &UnitLoanFact,
    ) -> bool {
        match self.checker.member_entry_scalar_root(call, list, control) {
            Some(symbol) => {
                matches!(row.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == symbol)
            }
            None => row.target() == &UnitLoanTarget::Temporary(control),
        }
    }

    pub(super) fn consume_normal_member(
        &mut self,
        id: ExpressionId,
        state: &mut ValueState,
    ) -> bool {
        let call = self.checker.unit_expression(id);
        let Some(permit) = state
            .borrow_call_transports
            .iter()
            .find(|row| row.consumer == call && row.member.is_some())
            .and_then(|row| row.member.clone())
        else {
            return false;
        };
        let Some(retirement) = self.finish_normal_member_retirement(id, permit, state) else {
            return false;
        };
        let NormalMemberRetirement {
            mut arguments,
            receiver,
        } = retirement;
        // The product's receiver comes from the actual planner drain, never the test observer.
        arguments.transaction.member_receiver = Some(receiver);
        arguments.publish(self);
        true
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
            if let Some(retirement) = Self::take_normal_borrow_retirement(call, index, state) {
                if let Some(scope) = self.active_same_backing_scope.filter(|scope| scope.mixed()) {
                    scope.end(
                        crate::ownership_checking::UnitDropPoint::CallReturn(call),
                        &retirement.transaction.consumer,
                    );
                }
                retirement.publish(self);
            }
        }
    }

    /// Remove the actual pair and its action handles; do not publish independent evidence.
    /// A member-specific caller must first prove its receiver and operand uniqueness.
    pub(super) fn take_normal_borrow_retirement(
        call: UnitExpressionId,
        index: usize,
        state: &mut ValueState,
    ) -> Option<NormalBorrowRetirement> {
        let Action::EndCallLoan(consumer) = &state.pending_loans.get(index)?.0 else {
            return None;
        };
        if consumer.call() != call || consumer.kind() != LoanKind::Shared {
            return None;
        }
        let transport_index = state.borrow_call_transports.iter().position(|pending| {
            pending.consumer == call
                && pending.argument == consumer.argument()
                && pending.source.target() == consumer.target()
        })?;
        let super::model::PendingLoan(Action::EndCallLoan(consumer), _, acquisition) =
            state.pending_loans.remove(index)
        else {
            unreachable!("matched actual consumer token")
        };
        let PendingTransport {
            source, transfer, ..
        } = state.borrow_call_transports.remove(transport_index);
        Some(NormalBorrowRetirement {
            transfer,
            transaction: UnitBorrowCallTransportFact {
                source,
                consumer,
                member_receiver: None,
                member_scalar: None,
            },
            acquisition,
        })
    }
}

#[cfg(test)]
mod tests;

impl PendingTransport {
    pub(super) fn mixed_range_source(
        &self,
        outer: UnitExpressionId,
        operand: UnitExpressionId,
    ) -> Option<&UnitLoanFact> {
        (self.consumer == outer && self.argument == operand).then_some(&self.source)
    }
}
