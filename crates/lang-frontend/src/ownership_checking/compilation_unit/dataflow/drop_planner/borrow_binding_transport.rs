//! Carry actual pending source tokens through explicit local borrow bindings.
mod auxiliary;
mod child;
pub(super) mod dependency_drop;
mod distinct;
#[cfg(feature = "d10-catalog-experiment")]
mod entry;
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
    #[cfg(feature = "d10-catalog-experiment")]
    entry: Option<entry::Observation>,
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
        #[cfg(feature = "d10-catalog-experiment")]
        {
            self.entry = None;
        }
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
        if call.receiver().is_some()
            || !matches!(call.target(), UnitCallTarget::Declaration(_))
            || !matches!(call.result_source(), CallableResultSource::Borrow(_))
        {
            return;
        }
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
        let observable = self.observes_binding_source(binding.binding(), &source, state);
        let dependency_owner = observable
            .then(|| self.binding_dependency_owner(&source, state))
            .flatten();
        state
            .borrow_binding_transports
            .push(PendingBindingTransport {
                #[cfg(feature = "d10-catalog-experiment")]
                entry: self.entry_binding_candidate(&source, binding.binding()),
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
        #[cfg(feature = "d10-catalog-experiment")]
        self.publish_entry_retirement(actions, &transaction, &binding_end);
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
