//! Carry actual pending source tokens through explicit local borrow bindings.
mod auxiliary;
mod child;
pub(super) mod dependency_drop;
mod distinct;
mod observation;
use super::action_source::ActionHandle;
use super::{DropPlanner, PlannerDropPoint, ValueState};
use crate::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{
        UnitBorrowBindingTransportFact, UnitIterationCleanupAction as Action, UnitLoanFact,
    },
    type_checking::{CallableResultSource, UnitCallTarget},
};

#[derive(Clone, Debug)]
pub(super) struct PendingBindingTransport {
    binding: UnitSymbolId,
    source: UnitLoanFact,
    source_begin: Option<ActionHandle>,
    handoff: Option<ActionHandle>,
    use_return: UseReturn,
    use_set: Option<super::action_source::BindingUseSetToken>,
    observable: bool,
    child: child::ChildState,
    dependency_owner: Option<super::OwnedValue>,
    auxiliary: Option<auxiliary::AuxiliaryObservation>,
    auxiliary_seen: bool,
    distinct: Option<distinct::DistinctObservation>,
    distinct_seen: bool,
}

#[derive(Clone, Debug)]
enum UseReturn {
    Unused,
    Unique(ActionHandle),
    Ambiguous,
}

// Observation identities never participate in the existing semantic retain condition.
impl PartialEq for PendingBindingTransport {
    fn eq(&self, other: &Self) -> bool {
        self.binding == other.binding && self.source == other.source
    }
}
impl Eq for PendingBindingTransport {}
impl PendingBindingTransport {
    pub(super) fn binding(&self) -> UnitSymbolId {
        self.binding
    }

    pub(super) fn loop_obligation(
        &self,
        binding: UnitSymbolId,
    ) -> Option<(&UnitLoanFact, &ActionHandle, &ActionHandle)> {
        (self.binding == binding).then_some(())?;
        Some((
            &self.source,
            self.source_begin.as_ref()?,
            self.handoff.as_ref()?,
        ))
    }
    pub(super) fn commit_indexed_local_handoff(
        &mut self,
        actions: &mut super::action_source::ActionSource,
        trace: &super::IndexedCallerTrace,
        generation: std::sync::Arc<()>,
    ) {
        if self.handoff.is_some()
            || self.binding != trace.binding
            || self.source.call() != trace.source.call()
            || self.source.argument() != trace.source.argument()
            || self.source.target() != &trace.origin
            || self.source.begin_span() != trace.begin
        {
            return;
        }
        let Some(begin) = &self.source_begin else {
            return;
        };
        self.handoff = actions.commit_indexed_local_handoff(
            self.binding,
            self.source.clone(),
            begin,
            generation,
        );
    }

    pub(super) fn activate_use_set(&mut self, actions: &mut super::action_source::ActionSource) {
        self.use_set = actions.activate_binding_use_set(
            self.binding,
            &self.source,
            self.source_begin.as_ref(),
            self.handoff.as_ref(),
        );
    }
    pub(super) fn capture_use_set_return(
        &mut self,
        actions: &mut super::action_source::ActionSource,
        loan: &UnitLoanFact,
        begin: Option<&ActionHandle>,
    ) {
        if let Some(token) = &mut self.use_set {
            actions.return_binding_use_set(token, loan, begin);
        }
    }
    /// Read the actual independent multi-use transport without changing old use-return state.
    pub(super) fn use_set_obligation(
        &self,
        binding: UnitSymbolId,
        source: &UnitLoanFact,
    ) -> Option<(
        &super::action_source::BindingUseSetToken,
        &ActionHandle,
        &ActionHandle,
    )> {
        if self.binding != binding || &self.source != source {
            return None;
        }
        Some((
            self.use_set.as_ref()?,
            self.source_begin.as_ref()?,
            self.handoff.as_ref()?,
        ))
    }
    /// Read the real still-unused transport, never reconstruct it from a declaration.
    pub(super) fn unused_obligation(
        &self,
        binding: UnitSymbolId,
        source: &UnitLoanFact,
    ) -> Option<(ActionHandle, ActionHandle)> {
        if self.binding != binding
            || &self.source != source
            || !matches!(self.use_return, UseReturn::Unused)
        {
            return None;
        }
        let begin = self.source_begin.as_ref()?;
        let handoff = self.handoff.as_ref()?;
        Some((begin.clone(), handoff.clone()))
    }
    pub(super) fn has_binding(&self, binding: UnitSymbolId) -> bool {
        self.binding == binding
    }

    fn record_use(&mut self, handle: Option<ActionHandle>) {
        self.use_return = match (&self.use_return, handle) {
            (UseReturn::Unused, Some(handle)) => UseReturn::Unique(handle),
            _ => UseReturn::Ambiguous,
        };
    }

    pub(super) fn commit_handoff(&mut self, binding: UnitSymbolId, handle: ActionHandle) {
        if self.binding == binding {
            self.handoff = Some(handle);
        }
    }

    pub(super) fn reconcile(&mut self, alternatives: &[Self]) {
        self.use_set = None;
        // This narrowly linear observation capability never crosses a merge.
        self.auxiliary = None;
        self.distinct = None;
        self.distinct_seen = true;
        self.auxiliary_seen = true;
        let mut matching = alternatives.iter().filter(|other| *other == self);
        let other = matching.next();
        let unique = matching.next().is_none();
        let same = |left: &Option<ActionHandle>, right: &Option<ActionHandle>| {
            left.as_ref()
                .zip(right.as_ref())
                .is_some_and(|(a, b)| a.same_record(b))
        };
        if let Some(other) = other.filter(|_| unique) {
            if !same(&self.source_begin, &other.source_begin) {
                self.source_begin = None;
            }
            if !same(&self.handoff, &other.handoff) {
                self.handoff = None;
            }
            let same_use = match (&self.use_return, &other.use_return) {
                (UseReturn::Unused, UseReturn::Unused) => true,
                (UseReturn::Unique(a), UseReturn::Unique(b)) => a.same_record(b),
                _ => false,
            };
            if !same_use {
                self.use_return = UseReturn::Ambiguous;
            }
            self.observable &= other.observable;
            if self.dependency_owner != other.dependency_owner {
                self.dependency_owner = None;
            }
            self.child.reconcile(&other.child);
            if self.source_begin.is_none() || self.handoff.is_none() {
                self.child.lose();
                self.dependency_owner = None;
            }
        } else {
            self.source_begin = None;
            self.handoff = None;
            self.use_return = UseReturn::Ambiguous;
            self.observable = false;
            self.dependency_owner = None;
            self.child.lose();
        }
    }
}

impl DropPlanner<'_, '_> {
    pub(super) fn transport_borrow_binding_source(&self, id: ExpressionId, state: &mut ValueState) {
        let source_call = self.checker.unit_expression(id);
        let Some(call) = self.checker.typed.call(source_call) else {
            return;
        };
        if !matches!(call.result_source(), CallableResultSource::Borrow(_)) {
            return;
        }
        let receiver = if call.receiver().is_some() {
            let Some(operand) = self.checker.member_binding_receiver(id) else {
                return;
            };
            Some(self.checker.unit_expression(operand))
        } else if matches!(call.target(), UnitCallTarget::Declaration(_)) {
            None
        } else {
            return;
        };
        let Some(binding) = self
            .borrow_bindings_initialized_by(source_call)
            .find(|binding| {
                binding.parent().is_none()
                    && state.pending_borrow_results.contains(&binding.binding())
            })
        else {
            return;
        };
        let Some(source) = binding.source_loan() else {
            return;
        };
        // A member call registers exactly one receiver token, not an argument
        // token as well. Transfer that pending acquisition before CallReturn
        // drains the remaining tokens. The checked loan is its public identity.
        let (source, source_begin) = if let Some(operand) = receiver {
            use crate::ownership_checking::{
                LoanKind, UnitLoanTarget, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
            };
            use crate::type_checking::UnitCallReceiverOrigin;
            if source.call() != source_call || source.argument() != operand {
                return;
            }
            let loans = Self::argument_registrations(
                &self.pending_loan_registrations,
                self.checker,
                &self.checker.loans[self.checker.source_loan_base..],
            );
            let Some([loan]) = loans.get(&(source_call, operand)).map(Vec::as_slice) else {
                return;
            };
            let UnitLoanTarget::Place(root) = loan.target() else {
                return;
            };
            if !root.is_root()
                || loan.kind() != LoanKind::Shared
                || loan.target() != binding.origin()
            {
                return;
            }
            let mut tokens = state.pending_loans.iter().enumerate().filter_map(
                |(index, pending)| match &pending.0 {
                    Action::EndReceiverLoan(fact) if fact.call() == source_call => {
                        Some((index, fact))
                    }
                    _ => None,
                },
            );
            let Some((index, fact)) = tokens.next() else {
                return;
            };
            if tokens.next().is_some()
                || fact.kind() != UnitReceiverOwnershipKind::SharedLoan
                || fact.source() != UnitCallReceiverOrigin::Expression(operand)
                || !matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place) if place == root)
                || fact.begin_span() != loan.begin_span()
                || fact.end_span() != loan.end_span()
                || fact.declaration_span() != loan.parameter_span()
            {
                return;
            }
            ((**loan).clone(), state.pending_loans.remove(index).2)
        } else {
            let Some(index) =
                state
                    .pending_loans
                    .iter()
                    .position(|super::model::PendingLoan(action, _, _)| {
                        matches!(action, Action::EndCallLoan(loan)
                if loan.call() == source.call()
                && loan.argument() == source.argument()
                && loan.target() == binding.origin()
                && (self.observes_borrow_auxiliary(loan, state)
                    || self.observes_indexed_formal(binding.binding(), loan, state)))
                    })
            else {
                return;
            };
            // The normal-return retain must not discard this token. Move it intact;
            // the binding endpoint alone cannot stand in for a source-token end.
            let super::model::PendingLoan(Action::EndCallLoan(source), _, source_begin) =
                state.pending_loans.remove(index)
            else {
                unreachable!("matched actual source token")
            };
            (source, source_begin)
        };
        let observable =
            receiver.is_none() && self.observes_binding_source(binding.binding(), &source, state);
        let dependency_owner = observable
            .then(|| self.binding_dependency_owner(&source, state))
            .flatten();
        state
            .borrow_binding_transports
            .push(PendingBindingTransport {
                binding: binding.binding(),
                source,
                source_begin,
                handoff: None,
                use_return: UseReturn::Unused,
                use_set: None,
                observable,
                child: child::ChildState::Never,
                dependency_owner,
                auxiliary: None,
                auxiliary_seen: false,
                distinct: None,
                distinct_seen: false,
            });
    }

    pub(super) fn finish_borrow_binding_transport(
        &mut self,
        binding: UnitSymbolId,
        point: PlannerDropPoint,
        state: &mut ValueState,
    ) -> Option<(UnitBorrowBindingTransportFact, PendingBindingTransport)> {
        // Invoked only after an actual initialized binding is removed. Existing
        // child-before-parent termination and owner cleanup remain authoritative.
        let index = state
            .borrow_binding_transports
            .iter()
            .position(|pending| pending.binding == binding)?;
        let pending = state.borrow_binding_transports.remove(index);
        let transaction = UnitBorrowBindingTransportFact {
            source: pending.source.clone(),
            binding: pending.binding,
            point: point.into_unit(self.checker.source_unit),
        };
        // Keep the old projection's publication point, before the binding-end record.
        self.borrow_binding_transports.push(transaction.clone());
        Some((transaction, pending))
    }
}

impl PendingBindingTransport {
    pub(super) fn close_use_set_retirement(
        &mut self,
        actions: &mut super::action_source::ActionSource,
        transaction: &UnitBorrowBindingTransportFact,
        binding_end: &ActionHandle,
    ) -> Option<super::action_source::BindingDropCause> {
        let token = self.use_set.take()?;
        actions.close_binding_use_set(token, transaction, binding_end)
    }
    pub(super) fn publish_retirement(
        self,
        actions: &mut super::action_source::ActionSource,
        transaction: UnitBorrowBindingTransportFact,
        binding_end: ActionHandle,
        indexed_local: bool,
    ) -> (Option<ActionHandle>, Option<ActionHandle>) {
        if indexed_local
            && !self.observable
            && self.auxiliary.is_none()
            && self.distinct.is_none()
            && self.source_begin.is_some()
            && self.handoff.is_some()
        {
            // The indexed call already moved its real token into this transaction.
            // Do not route it through the older single-parameter region predicate.
            return (
                actions.retire_binding_source(
                    transaction,
                    self.source_begin,
                    self.handoff,
                    None,
                    binding_end,
                ),
                None,
            );
        }
        if self.observable {
            let use_return = match &self.use_return {
                UseReturn::Unique(handle) => Some(handle.clone()),
                UseReturn::Unused | UseReturn::Ambiguous => None,
            };
            let Some(retirement) = actions.retire_binding_source(
                transaction,
                self.source_begin,
                self.handoff,
                use_return,
                binding_end,
            ) else {
                return (None, None);
            };
            if matches!(self.use_return, UseReturn::Unused)
                && let child::ChildState::Retired {
                    retirement: child, ..
                } = self.child
                && let Some(owner) = self.dependency_owner
            {
                actions.attach_binding_dependency(&retirement, child, owner);
            }
            (Some(retirement), None)
        } else if self.auxiliary.is_some() {
            (
                None,
                self.publish_auxiliary_retirement(actions, transaction, binding_end),
            )
        } else {
            (
                None,
                self.publish_distinct_retirement(actions, transaction, binding_end),
            )
        }
    }
}

#[cfg(test)]
mod tests;
