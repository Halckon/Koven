//! The cleanup projections and acquisition observation share one append-only source.
mod auxiliary_binding_regions;
mod auxiliary_retirements;
pub(super) mod lexical_owned_sibling;
mod normal_direct_sibling;
pub(super) mod binding_child_links;
mod binding_dependency_drops;
mod binding_links;
mod binding_regions;
mod binding_use_sets;
#[cfg(feature = "d10-catalog-experiment")]
pub(super) mod entry_binding;
mod loop_invariant;
pub(super) use binding_use_sets::{
    Expected as BindingUseSetExpected, Token as BindingUseSetToken, UseRole as BindingUseRole,
};
pub(super) use loop_invariant::{Plan as LoopInvariantPlan, Token as LoopInvariantToken};
mod child_regions;
mod distinct_auxiliary_binding_regions;
mod distinct_auxiliary_retirements;
mod later_auxiliary_binding_regions;
pub(super) use binding_dependency_drops::BindingDropCause;
mod bounded_forward;
mod multi_continuation;
mod single_continuation;
pub(super) use multi_continuation::{MultiCause, MultiResume, MultiState};
pub(super) use single_continuation::{SingleCause, SingleResume, SingleState};
mod branch_forward_regions;
mod consumer_links;
mod forward_links;
mod forward_regions;
mod nested_forward_lineage;
mod nested_forward_regions;
use super::PlannerDropPoint;
use crate::name_resolution::UnitSymbolId;
use crate::ownership_checking::{
    BorrowBindingEndFact, UnitBorrowCallHandoffFact, UnitDropPoint, UnitIterationCleanupAction,
    UnitLoanFact,
};
pub(super) use bounded_forward::{BoundedCause, BoundedState};
pub(super) use nested_forward_lineage::NestedForwardCause;
pub(super) use nested_forward_regions::ContinuationToken;
use std::sync::Arc;
type BindingEnd = BorrowBindingEndFact<UnitSymbolId, UnitDropPoint>;

#[derive(Clone, Debug)]
pub(super) struct ActionHandle {
    identity: Arc<()>,
    index: usize,
}
impl ActionHandle {
    pub(super) fn precedes(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.identity, &other.identity) && self.index < other.index
    }

    pub(super) fn resolves_finished_drop(
        &self,
        observation: &crate::ownership_checking::UnitLoanActionObservation,
        point: UnitDropPoint,
        fact: crate::ownership_checking::UnitDropFact,
    ) -> bool {
        Arc::ptr_eq(&self.identity, &observation.identity)
            && observation
                .action_id(self.index)
                .and_then(|id| observation.action(&id))
                == Some(&crate::ownership_checking::UnitLoanAction::Cleanup {
                    point,
                    action: UnitIterationCleanupAction::Drop(fact),
                })
    }

    pub(super) fn same_record(&self, other: &Self) -> bool {
        self.index == other.index && Arc::ptr_eq(&self.identity, &other.identity)
    }
}

pub(super) struct ActionSource {
    #[cfg(feature = "d10-catalog-experiment")]
    entry_binding_evidence: Vec<crate::ownership_checking::compilation_unit::d10_catalog_experiment::EntryBindingEvidence>,
    identity: Arc<()>,
    binding_use_sets: Vec<binding_use_sets::Candidate>,
    loop_invariants: Vec<loop_invariant::Candidate>,
    loop_returns: Vec<loop_invariant::Returned>,
    records: Vec<Record>,
    cleanups: usize,
    regions: Vec<crate::ownership_checking::compilation_unit::loan_region_validation::Candidate>,
    binding_regions:
        Vec<crate::ownership_checking::compilation_unit::loan_binding_region_validation::Candidate>,
    active_binding_region: Option<usize>,
    auxiliary_binding_regions: Vec<crate::ownership_checking::compilation_unit::loan_auxiliary_binding_region_validation::Candidate>,
    active_auxiliary_binding_region: Option<usize>,
    distinct_auxiliary_binding_regions: Vec<crate::ownership_checking::compilation_unit::loan_distinct_auxiliary_binding_region_validation::Candidate>,
    active_distinct_auxiliary_binding_region: Option<usize>,
    later_auxiliary_binding_regions: Vec<crate::ownership_checking::compilation_unit::loan_later_auxiliary_binding_region_validation::Candidate>,
    active_later_auxiliary_binding_region: Option<usize>,
    child_regions:
        Vec<crate::ownership_checking::compilation_unit::loan_child_region_validation::Candidate>,
    active_child_region: Option<usize>,
    dependency_drops: Vec<binding_dependency_drops::AppendedDrop>,
    auxiliary_retirements: Vec<auxiliary_retirements::Candidate>,
    distinct_auxiliary_retirements: Vec<distinct_auxiliary_retirements::Candidate>,
    forward_regions: Vec<forward_regions::Candidate>,
    branch_forward_regions: Vec<branch_forward_regions::Candidate>,
    nested_regions: Vec<nested_forward_regions::Candidate>,
    bounded_regions: Vec<bounded_forward::Candidate>,
    single_regions: Vec<single_continuation::Candidate>,
    multi_regions: Vec<multi_continuation::Candidate>,
    nested_entries: Vec<nested_forward_lineage::Entry>,
    nested_handoffs: Vec<(usize, NestedForwardCause)>,
    branch_entries: Vec<(crate::ownership_checking::UnitLoanForwardBranch, usize)>,
    pub(super) enabled: bool,
}

enum Record {
    Begin(UnitLoanFact),
    ReceiverBegin(crate::ownership_checking::UnitReceiverOwnershipFact),
    ReceiverReserve(crate::ownership_checking::UnitReceiverOwnershipFact),
    ReceiverActivate(crate::ownership_checking::UnitReceiverOwnershipFact),
    ReceiverEnd(crate::ownership_checking::UnitReceiverCallReturnEndFact),
    BorrowHandoffCommitted(UnitBorrowCallHandoffFact),
    BorrowBindingEnd(BindingEnd),
    BorrowBindingUseReturned(binding_links::UseReturn),
    BorrowBindingSourceRetired(binding_links::SourceRetirement),
    BorrowBindingChildCommitted(binding_child_links::Commit),
    BorrowBindingChildUseReturned(binding_child_links::UseReturn),
    BorrowBindingChildRetired(binding_child_links::Retirement),
    BorrowConsumerTransfer {
        source: UnitLoanFact,
        acquisition: Option<ActionHandle>,
        consumer: crate::type_checking::UnitExpressionId,
        argument: crate::type_checking::UnitExpressionId,
    },
    BorrowConsumerRetired {
        transfer: Option<ActionHandle>,
        acquisition: Option<ActionHandle>,
        transaction: crate::ownership_checking::UnitBorrowCallTransportFact,
    },
    BorrowForwardHandoff {
        transaction: crate::ownership_checking::UnitBorrowForwardTransportFact,
        cause: Option<super::borrow_forward_transport::ForwardCause>,
        completed: Option<super::borrow_forward_transport::ForwardScope>,
    },
    Cleanup((PlannerDropPoint, UnitIterationCleanupAction)),
}

impl Default for ActionSource {
    fn default() -> Self {
        Self {
            #[cfg(feature = "d10-catalog-experiment")]
            entry_binding_evidence: Vec::new(),
            identity: Arc::new(()),
            records: Vec::new(),
            binding_use_sets: Vec::new(),
            loop_invariants: Vec::new(),
            loop_returns: Vec::new(),
            cleanups: 0,
            regions: Vec::new(),
            binding_regions: Vec::new(),
            active_binding_region: None,
            auxiliary_binding_regions: Vec::new(),
            active_auxiliary_binding_region: None,
            distinct_auxiliary_binding_regions: Vec::new(),
            active_distinct_auxiliary_binding_region: None,
            later_auxiliary_binding_regions: Vec::new(),
            active_later_auxiliary_binding_region: None,
            child_regions: Vec::new(),
            active_child_region: None,
            dependency_drops: Vec::new(),
            auxiliary_retirements: Vec::new(),
            distinct_auxiliary_retirements: Vec::new(),
            forward_regions: Vec::new(),
            branch_forward_regions: Vec::new(),
            branch_entries: Vec::new(),
            nested_entries: Vec::new(),
            nested_regions: Vec::new(),
            bounded_regions: Vec::new(),
            single_regions: Vec::new(),
            multi_regions: Vec::new(),
            nested_handoffs: Vec::new(),
            enabled: true,
        }
    }
}

impl ActionSource {
    pub(super) fn enter_forward_branch(
        &mut self,
        branch: crate::ownership_checking::UnitLoanForwardBranch,
    ) -> Option<usize> {
        if !self.enabled {
            return None;
        }
        let index = self.branch_entries.len();
        self.branch_entries.push((branch, self.records.len()));
        Some(index)
    }
    pub(super) fn enter_region(
        &mut self,
        mut candidate: crate::ownership_checking::compilation_unit::loan_region_validation::Candidate,
    ) -> usize {
        let index = self.regions.len();
        // Only actual planner entry/completion owns these cursors, never admission.
        candidate.start = self.records.len();
        candidate.end = None;
        self.regions.push(candidate);
        index
    }
    pub(super) fn complete_region(&mut self, index: usize) {
        self.regions[index].end = Some(self.records.len());
    }

    pub(super) fn push(&mut self, cleanup: (PlannerDropPoint, UnitIterationCleanupAction)) {
        self.push_with_binding_drop(cleanup, None);
    }

    pub(super) fn push_with_binding_drop(
        &mut self,
        cleanup: (PlannerDropPoint, UnitIterationCleanupAction),
        cause: Option<BindingDropCause>,
    ) {
        let handle = self.next_handle();
        self.records.push(Record::Cleanup(cleanup));
        self.cleanups += 1;
        if let Some(cause) = cause {
            self.record_binding_drop(cause, handle);
        }
    }

    pub(super) fn begin(&mut self, loan: UnitLoanFact) -> Option<ActionHandle> {
        if !self.enabled {
            return None;
        }
        let handle = ActionHandle {
            identity: self.identity.clone(),
            index: self.records.len(),
        };
        self.records.push(Record::Begin(loan));
        Some(handle)
    }

    pub(super) fn begin_receiver(
        &mut self,
        receiver: crate::ownership_checking::UnitReceiverOwnershipFact,
    ) {
        if !self.enabled {
            return;
        }
        match receiver.kind() {
            crate::ownership_checking::UnitReceiverOwnershipKind::SharedLoan => {
                self.records.push(Record::ReceiverBegin(receiver))
            }
            crate::ownership_checking::UnitReceiverOwnershipKind::ExclusiveLoan
                if receiver.is_receiver_reservation() =>
            {
                self.records.push(Record::ReceiverReserve(receiver))
            }
            _ => {}
        }
    }

    pub(super) fn activate_receiver(
        &mut self,
        receiver: crate::ownership_checking::UnitReceiverOwnershipFact,
    ) {
        if self.enabled {
            self.records.push(Record::ReceiverActivate(receiver));
        }
    }

    pub(super) fn end_receiver(
        &mut self,
        end: crate::ownership_checking::UnitReceiverCallReturnEndFact,
    ) {
        // Kept with observation disabled: the legacy table is a projection of this source.
        self.records.push(Record::ReceiverEnd(end));
    }

    pub(super) fn receiver_return_ends(
        &self,
    ) -> Vec<crate::ownership_checking::UnitReceiverCallReturnEndFact> {
        self.records
            .iter()
            .filter_map(|record| match record {
                Record::ReceiverEnd(end)
                    if end.receiver().kind()
                        == crate::ownership_checking::UnitReceiverOwnershipKind::SharedLoan =>
                {
                    Some(end.clone())
                }
                _ => None,
            })
            .collect()
    }

    pub(super) fn commit_borrow_handoff(
        &mut self,
        fact: UnitBorrowCallHandoffFact,
    ) -> ActionHandle {
        // Even observer-off retains the source used by the old public projection.
        let handle = self.next_handle();
        self.records.push(Record::BorrowHandoffCommitted(fact));
        handle
    }

    pub(super) fn end_borrow_binding(&mut self, fact: BindingEnd) -> ActionHandle {
        // Each actual retirement has its own record. Only the old projection deduplicates.
        let handle = self.next_handle();
        self.records.push(Record::BorrowBindingEnd(fact));
        self.close_loop_invariants(&fact, &handle);
        handle
    }

    fn next_handle(&self) -> ActionHandle {
        ActionHandle {
            identity: self.identity.clone(),
            index: self.records.len(),
        }
    }

    pub(super) fn return_binding_use(
        &mut self,
        binding: UnitSymbolId,
        loan: UnitLoanFact,
        source_begin: Option<ActionHandle>,
        handoff: Option<ActionHandle>,
        begin: Option<ActionHandle>,
    ) -> Option<ActionHandle> {
        if !self.enabled {
            return None;
        }
        let handle = self.next_handle();
        self.records
            .push(Record::BorrowBindingUseReturned(binding_links::UseReturn {
                binding,
                loan,
                source_begin,
                handoff,
                begin,
            }));
        Some(handle)
    }

    pub(super) fn retire_binding_source(
        &mut self,
        transaction: crate::ownership_checking::UnitBorrowBindingTransportFact,
        source_begin: Option<ActionHandle>,
        handoff: Option<ActionHandle>,
        use_return: Option<ActionHandle>,
        binding_end: ActionHandle,
    ) -> Option<ActionHandle> {
        if self.enabled {
            let handle = self.next_handle();
            self.records.push(Record::BorrowBindingSourceRetired(
                binding_links::SourceRetirement {
                    transaction,
                    source_begin,
                    handoff,
                    use_return,
                    binding_end,
                    dependency: None,
                    dependency_seen: false,
                },
            ));
            Some(handle)
        } else {
            None
        }
    }

    pub(super) fn borrow_handoffs(&self) -> Vec<UnitBorrowCallHandoffFact> {
        self.records
            .iter()
            .filter_map(|record| match record {
                Record::BorrowHandoffCommitted(fact) => Some(fact.clone()),
                _ => None,
            })
            .collect()
    }

    pub(super) fn borrow_binding_ends(&self) -> Vec<BindingEnd> {
        let mut ends = Vec::new();
        for record in &self.records {
            if let Record::BorrowBindingEnd(fact) = record
                && !ends.contains(fact)
            {
                ends.push(*fact);
            }
        }
        ends
    }

    pub(super) fn transfer_consumer(
        &mut self,
        source: &UnitLoanFact,
        consumer: crate::type_checking::UnitExpressionId,
        argument: crate::type_checking::UnitExpressionId,
        acquisition: Option<ActionHandle>,
    ) -> ActionHandle {
        let handle = ActionHandle {
            identity: self.identity.clone(),
            index: self.records.len(),
        };
        self.records.push(Record::BorrowConsumerTransfer {
            source: source.clone(),
            acquisition,
            consumer,
            argument,
        });
        handle
    }

    pub(super) fn retire_consumer(
        &mut self,
        transfer: Option<ActionHandle>,
        transaction: crate::ownership_checking::UnitBorrowCallTransportFact,
        acquisition: Option<ActionHandle>,
    ) {
        self.records.push(Record::BorrowConsumerRetired {
            acquisition,
            transfer,
            transaction,
        });
    }

    pub(super) fn consumer_transports(
        &self,
    ) -> Vec<crate::ownership_checking::UnitBorrowCallTransportFact> {
        self.records
            .iter()
            .filter_map(|record| match record {
                Record::BorrowConsumerRetired { transaction, .. } => Some(transaction.clone()),
                _ => None,
            })
            .collect()
    }

    pub(super) fn forward_handoff(
        &mut self,
        transaction: crate::ownership_checking::UnitBorrowForwardTransportFact,
        cause: Option<super::borrow_forward_transport::ForwardCause>,
        completed: Option<super::borrow_forward_transport::ForwardScope>,
    ) {
        // Bind the actual append handle, never search for an equal published record.
        let handle = self.next_handle();
        self.record_forward_region_handoff(completed, handle);
        // This is the unique old-table source, even with observation disabled.
        self.records.push(Record::BorrowForwardHandoff {
            transaction,
            cause,
            completed,
        });
    }

    pub(super) fn forward_transports(
        &self,
    ) -> Vec<crate::ownership_checking::UnitBorrowForwardTransportFact> {
        self.records
            .iter()
            .filter_map(|record| match record {
                Record::BorrowForwardHandoff { transaction, .. } => Some(transaction.clone()),
                _ => None,
            })
            .collect()
    }

    pub(super) fn newly_recorded_drop(
        &self,
        previous_cleanups: usize,
        point: PlannerDropPoint,
        expected: crate::ownership_checking::UnitDropFact,
    ) -> Option<(usize, ActionHandle)> {
        if self.cleanups != previous_cleanups + 1 {
            return None;
        }
        let (index, cleanup) =
            self.records
                .iter()
                .enumerate()
                .rev()
                .find_map(|(index, record)| match record {
                    Record::Cleanup(cleanup) => Some((index, cleanup)),
                    _ => None,
                })?;
        (*cleanup == (point, UnitIterationCleanupAction::Drop(expected))).then(|| {
            (
                previous_cleanups,
                ActionHandle {
                    identity: self.identity.clone(),
                    index,
                },
            )
        })
    }

    // An exact provisional cursor at actual Planner emission. Identity is
    // checked on both ends before slicing. Never expose ordinal arithmetic.
    pub(super) fn finite_cleanup_checkpoint(&self) -> ActionHandle {
        self.next_handle()
    }

    /// No transferable link/id carrier accompanies these exact selected-root
    /// cleanup records. Dense residual ordinals are never moved or renumbered.
    pub(super) fn conditional_break_has_no_action_links(&self) -> bool {
        self.records
            .iter()
            .all(|record| matches!(record, Record::Cleanup(_)))
            && self.has_no_link_carriers()
    }

    /// Independent catalog callers must preserve or explicitly disallow
    /// lineage carriers; they cannot reconstruct links by matching records.
    pub(super) fn has_no_link_carriers(&self) -> bool {
        self.regions.is_empty() && self.has_no_non_region_link_carriers()
    }

    fn has_no_non_region_link_carriers(&self) -> bool {
        #[cfg(feature = "d10-catalog-experiment")]
        if !self.entry_binding_evidence.is_empty() {
            return false;
        }
        self.binding_use_sets.is_empty()
            && self.loop_invariants.is_empty()
            && self.loop_returns.is_empty()
            && self.binding_regions.is_empty()
            && self.active_binding_region.is_none()
            && self.auxiliary_binding_regions.is_empty()
            && self.active_auxiliary_binding_region.is_none()
            && self.distinct_auxiliary_binding_regions.is_empty()
            && self.active_distinct_auxiliary_binding_region.is_none()
            && self.later_auxiliary_binding_regions.is_empty()
            && self.active_later_auxiliary_binding_region.is_none()
            && self.child_regions.is_empty()
            && self.active_child_region.is_none()
            && self.dependency_drops.is_empty()
            && self.auxiliary_retirements.is_empty()
            && self.distinct_auxiliary_retirements.is_empty()
            && self.forward_regions.is_empty()
            && self.branch_forward_regions.is_empty()
            && self.nested_regions.is_empty()
            && self.bounded_regions.is_empty()
            && self.single_regions.is_empty()
            && self.multi_regions.is_empty()
            && self.nested_entries.is_empty()
            && self.nested_handoffs.is_empty()
            && self.branch_entries.is_empty()
    }

    // The named nested plan may retain these source-original, non-authorizing
    // observation windows. Their actual calls and actions are checked again on
    // the finished catalog, retaining the exact issuing identity.

    pub(super) fn has_only_nested_call_windows(&self) -> bool {
        let [terminal, reader, indirect] = self.regions.as_slice() else {
            return false;
        };
        self.has_no_non_region_link_carriers()
            && [terminal, reader, indirect].into_iter().all(|region| {
                region.callable.is_none()
                    && region.expected.is_none()
                    && region.named.is_none()
                    && region.receiver.is_none()
                    && region.consumer.is_none()
            })
            && [terminal.protocol, reader.protocol, indirect.protocol] == [1, 3, 1]
            && terminal.start.checked_add(1) == Some(reader.start)
            && terminal.end == Some(reader.start)
            && reader.start.checked_add(2) == Some(indirect.start)
            && reader.end == Some(indirect.start)
            && indirect.start == self.records.len()
            && indirect.end == Some(indirect.start)
    }

    /// Test-local immutable cut only; never used by ordinary action queries.
    pub(super) fn conditional_break_cut_residue(
        &self,
        [start, end]: [&ActionHandle; 2],
        selected: [&ActionHandle; 2],
        source: crate::name_resolution::SourceUnitId,
    ) -> Option<impl Iterator<Item = &(PlannerDropPoint, UnitIterationCleanupAction)>> {
        let _: [(UnitDropPoint, UnitIterationCleanupAction); 2] =
            self.exact_cleanup_cut([start, end], source)?;
        if !selected[0].same_record(start)
            || !Arc::ptr_eq(&self.identity, &selected[1].identity)
            || selected[1].index != start.index + 1
        {
            return None;
        }
        let cut = start.index..end.index;
        Some(
            self.records
                .iter()
                .enumerate()
                .filter_map(move |(i, row)| match row {
                    Record::Cleanup(action) if !cut.contains(&i) => Some(action),
                    _ => None,
                }),
        )
    }

    pub(super) fn conditional_break_drop_handles(
        &self,
    ) -> Vec<(
        ActionHandle,
        UnitDropPoint,
        crate::ownership_checking::UnitDropFact,
    )> {
        self.records
            .iter()
            .enumerate()
            .filter_map(|(index, record)| match record {
                Record::Cleanup((_, UnitIterationCleanupAction::Drop(fact))) => Some((
                    ActionHandle {
                        identity: self.identity.clone(),
                        index,
                    },
                    fact.point(),
                    *fact,
                )),
                _ => None,
            })
            .collect()
    }

    pub(super) fn shares_action_identity(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.identity, &other.identity)
    }

    pub(super) fn exact_cleanup_cut<const N: usize>(
        &self,
        [start, end]: [&ActionHandle; 2],
        source: crate::name_resolution::SourceUnitId,
    ) -> Option<[(UnitDropPoint, UnitIterationCleanupAction); N]> {
        if !Arc::ptr_eq(&self.identity, &start.identity)
            || !Arc::ptr_eq(&self.identity, &end.identity)
            || end.index.checked_sub(start.index)? != N
        {
            #[cfg(test)]
            eprintln!(
                "finite parent cut rejected: expected={N} ordinals={}..{} same_source={}",
                start.index,
                end.index,
                Arc::ptr_eq(&self.identity, &start.identity)
                    && Arc::ptr_eq(&self.identity, &end.identity)
            );
            return None;
        }
        Self::exact_cleanup_records(self.records.get(start.index..end.index)?, source)
    }

    pub(super) fn exact_worker_cleanups<const N: usize>(
        &self,
        source: crate::name_resolution::SourceUnitId,
    ) -> Option<[(UnitDropPoint, UnitIterationCleanupAction); N]> {
        Self::exact_cleanup_records(&self.records, source)
    }

    fn exact_cleanup_records<const N: usize>(
        records: &[Record],
        source: crate::name_resolution::SourceUnitId,
    ) -> Option<[(UnitDropPoint, UnitIterationCleanupAction); N]> {
        if records.len() != N
            || records
                .iter()
                .any(|entry| !matches!(entry, Record::Cleanup(_)))
        {
            #[cfg(test)]
            {
                let cleanups: Vec<_> = records
                    .iter()
                    .enumerate()
                    .filter_map(|(index, record)| match record {
                        Record::Cleanup((point, action)) => {
                            Some((index, point.into_unit(source), action))
                        }
                        _ => None,
                    })
                    .collect();
                let other: Vec<_> = records
                    .iter()
                    .enumerate()
                    .filter_map(|(index, record)| {
                        (!matches!(record, Record::Cleanup(_)))
                            .then(|| (index, std::mem::discriminant(record)))
                    })
                    .collect();
                eprintln!(
                    "finite stream rejected: expected={N} raw={} cleanups={cleanups:?} other={other:?}",
                    records.len()
                );
            }
            return None;
        }
        let mut actions = Vec::with_capacity(N);
        for record in records {
            let Record::Cleanup((point, action)) = record else {
                return None;
            };
            actions.push((point.into_unit(source), action.clone()));
        }
        actions.try_into().ok()
    }

    pub(super) fn break_checkpoint(&self) -> usize {
        self.records.len()
    }

    pub(super) fn break_cleanup_since(
        &self,
        cursor: usize,
    ) -> impl Iterator<Item = &(PlannerDropPoint, UnitIterationCleanupAction)> {
        self.records[cursor..]
            .iter()
            .filter_map(|record| match record {
                Record::Cleanup(action) => Some(action),
                _ => None,
            })
    }

    pub(super) fn len(&self) -> usize {
        self.cleanups
    }

    pub(super) fn iter(
        &self,
    ) -> impl Iterator<Item = &(PlannerDropPoint, UnitIterationCleanupAction)> {
        self.records.iter().filter_map(|record| match record {
            Record::Cleanup(cleanup) => Some(cleanup),
            Record::Begin(_)
            | Record::ReceiverActivate(_)
            | Record::ReceiverReserve(_)
            | Record::ReceiverBegin(_)
            | Record::ReceiverEnd(_)
            | Record::BorrowHandoffCommitted(_)
            | Record::BorrowBindingEnd(_)
            | Record::BorrowBindingUseReturned(_)
            | Record::BorrowBindingSourceRetired(_)
            | Record::BorrowBindingChildCommitted(_)
            | Record::BorrowBindingChildUseReturned(_)
            | Record::BorrowBindingChildRetired(_)
            | Record::BorrowConsumerTransfer { .. }
            | Record::BorrowConsumerRetired { .. }
            | Record::BorrowForwardHandoff { .. } => None,
        })
    }

    pub(super) fn finish(
        self,
        source: crate::name_resolution::SourceUnitId,
        file: crate::source::SourceId,
    ) -> Vec<crate::ownership_checking::UnitLoanActionObservation> {
        if !self.enabled {
            return Vec::new();
        }
        #[cfg(test)]
        let this = loop_invariant::tests::mutate(self);
        #[cfg(not(test))]
        let this = self;
        this.finish_observations(source, file)
    }

    fn finish_observations(
        self,
        source: crate::name_resolution::SourceUnitId,
        file: crate::source::SourceId,
    ) -> Vec<crate::ownership_checking::UnitLoanActionObservation> {
        use crate::ownership_checking::UnitLoanAction;
        let loop_invariant_lineages = self.validate_loop_invariants();
        let child_links =
            binding_child_links::validate(&self.records, &self.identity, source, file);
        let auxiliary_retirements = self.validate_auxiliary_retirements(source, file);
        let distinct_auxiliary_retirements =
            self.validate_distinct_auxiliary_retirements(source, file);
        let binding_links = binding_links::validate(&self.records, &self.identity, source, file);
        let binding_dependency_drops = binding_dependency_drops::validate(
            &self.records,
            &self.identity,
            &self.dependency_drops,
            &child_links,
            &binding_links,
            source,
            file,
        );
        let consumer_links = consumer_links::validate(&self.records, &self.identity, source, file);
        let acquisitions =
            consumer_links::acquisitions(&self.records, &self.identity, &consumer_links);
        let forward_links = forward_links::validate(
            &self.records,
            &self.identity,
            source,
            file,
            &self.branch_entries,
        );
        let forward_regions = self.validate_forward_regions(&forward_links);
        let branch_forward_regions = self.validate_branch_regions(&forward_links);
        let nested_forward_lineages = self.nested_lineages(source, file);
        let nested_forward_regions = self.finish_nested_regions(&nested_forward_lineages);
        let bounded_forward_regions = self.finish_bounded();
        let bounded_continuation_regions = self.finish_single();
        let bounded_multi_continuation_regions = self.finish_multi();
        let identity = self.identity;
        let actions: Vec<_> = self
            .records
            .into_iter()
            .enumerate()
            .map(|(index, record)| match record {
                Record::Begin(loan) => UnitLoanAction::Begin(loan),
                Record::ReceiverBegin(receiver) => UnitLoanAction::ReceiverBegin(receiver),
                Record::ReceiverReserve(receiver) => UnitLoanAction::ReceiverReserve(receiver),
                Record::ReceiverActivate(receiver) => UnitLoanAction::ReceiverActivate(receiver),
                Record::ReceiverEnd(end) => UnitLoanAction::ReceiverEnd(end),
                Record::BorrowHandoffCommitted(fact) => {
                    UnitLoanAction::BorrowHandoffCommitted(fact)
                }
                Record::BorrowBindingEnd(fact) => UnitLoanAction::BorrowBindingEnd(fact),
                Record::BorrowBindingUseReturned(fact) => {
                    let links = binding_links.get(&index).copied().unwrap_or_default();
                    UnitLoanAction::BorrowBindingUseReturned(
                        crate::ownership_checking::UnitLoanBindingUseReturn {
                            identity: identity.clone(),
                            binding: fact.binding,
                            loan: fact.loan,
                            source_begin: links.source_begin,
                            handoff: links.handoff,
                            begin: links.begin,
                        },
                    )
                }
                Record::BorrowBindingSourceRetired(fact) => {
                    let links = binding_links.get(&index).copied().unwrap_or_default();
                    UnitLoanAction::BorrowBindingSourceRetired(
                        crate::ownership_checking::UnitLoanBindingSourceRetirement {
                            identity: identity.clone(),
                            transaction: fact.transaction,
                            source_begin: links.source_begin,
                            handoff: links.handoff,
                            use_return: links.use_return,
                            binding_end: links.binding_end,
                        },
                    )
                }
                Record::BorrowBindingChildCommitted(fact) => fact.into_action(
                    identity.clone(),
                    child_links.get(&index).copied().unwrap_or_default(),
                ),
                Record::BorrowBindingChildUseReturned(fact) => fact.into_action(
                    identity.clone(),
                    child_links.get(&index).copied().unwrap_or_default(),
                ),
                Record::BorrowBindingChildRetired(fact) => fact.into_action(
                    identity.clone(),
                    child_links.get(&index).copied().unwrap_or_default(),
                ),
                Record::BorrowConsumerTransfer {
                    source,
                    consumer,
                    argument,
                    ..
                } => UnitLoanAction::BorrowConsumerTransfer {
                    source,
                    consumer,
                    argument,
                },
                Record::BorrowConsumerRetired { transaction, .. } => {
                    UnitLoanAction::BorrowConsumerRetired(
                        crate::ownership_checking::UnitLoanConsumerRetirement {
                            identity: identity.clone(),
                            transfer: consumer_links.get(&index).copied(),
                            source_begin: acquisitions.get(&index).map(|&(source, _)| source),
                            consumer_begin: acquisitions.get(&index).map(|&(_, consumer)| consumer),
                            transaction,
                        },
                    )
                }
                Record::BorrowForwardHandoff {
                    transaction, cause, ..
                } => {
                    let link = forward_links.get(&index);
                    UnitLoanAction::BorrowForwardHandoff(
                        crate::ownership_checking::UnitLoanForwardHandoff {
                            identity: identity.clone(),
                            source_begin: link.map(|&(begin, _)| begin),
                            callable: link.map(|&(_, callable)| callable),
                            branch: link.and_then(|_| cause.and_then(|cause| cause.scope.branch)),
                            transaction,
                        },
                    )
                }
                Record::Cleanup((point, action)) => UnitLoanAction::Cleanup {
                    point: point.into_unit(source),
                    action,
                },
            })
            .collect();
        let regions = self
            .regions
            .into_iter()
            .map(|region| region.finish(identity.clone(), &actions))
            .collect();
        let binding_regions = self
            .binding_regions
            .into_iter()
            .map(|region| region.finish(identity.clone(), &actions))
            .collect();
        let auxiliary_binding_regions = self
            .auxiliary_binding_regions
            .into_iter()
            .map(|region| region.finish(identity.clone(), &actions, &auxiliary_retirements))
            .collect();
        let distinct_auxiliary_binding_regions = self
            .distinct_auxiliary_binding_regions
            .into_iter()
            .map(|region| {
                region.finish(identity.clone(), &actions, &distinct_auxiliary_retirements)
            })
            .collect();
        let mut multi_binding_regions = Vec::new();
        let mut binding_use_sets = Vec::new();
        let mut binding_use_set_retirements = Vec::new();
        for candidate in self.binding_use_sets {
            let retirement = candidate.source_retirement(&identity, &actions);
            if let Some(use_set) = candidate.clone().finish(&identity, &actions) {
                if let Some((source_owner, source_drop)) = retirement {
                    let retirement = crate::ownership_checking::UnitLoanBindingUseSetRetirement {
                        use_set: use_set.clone(),
                        source_owner,
                        source_drop,
                    };
                    if let Some(region) =
                        candidate.complete_region(&identity, &actions, &retirement)
                    {
                        multi_binding_regions.push(region);
                    }
                    binding_use_set_retirements.push(retirement);
                }
                binding_use_sets.push(use_set);
            }
        }
        let mut later_auxiliary_binding_regions = Vec::new();
        let mut auxiliary_sequence_regions = Vec::new();
        let mut interleaved_auxiliary_regions = Vec::new();
        for region in self.later_auxiliary_binding_regions {
            use crate::ownership_checking::compilation_unit::loan_later_auxiliary_binding_region_validation::Protocol;
            match region.protocol {
                Protocol::Interleaved => {
                    interleaved_auxiliary_regions.push(region.finish_interleaved(
                        identity.clone(),
                        &actions,
                        &distinct_auxiliary_retirements,
                    ))
                }
                Protocol::Sequence => auxiliary_sequence_regions.push(region.finish_sequence(
                    identity.clone(),
                    &actions,
                    &distinct_auxiliary_retirements,
                )),
                Protocol::Single | Protocol::Unsupported => later_auxiliary_binding_regions.push(
                    region.finish(identity.clone(), &actions, &distinct_auxiliary_retirements),
                ),
            }
        }
        let child_regions = self
            .child_regions
            .into_iter()
            .map(|region| {
                let mut matching = binding_dependency_drops.iter().filter(|dependency| {
                    dependency.root() == region.scope.root
                        && dependency.parent() == region.scope.parent
                        && dependency.child() == region.scope.child
                });
                let dependency = matching.next().filter(|_| matching.next().is_none());
                let removed = dependency.and_then(|dependency| {
                    binding_dependency_drops::removed_owner(&self.dependency_drops, dependency)
                });
                region.finish(identity.clone(), &actions, dependency, removed)
            })
            .collect();
        vec![crate::ownership_checking::UnitLoanActionObservation {
            #[cfg(feature = "d10-catalog-experiment")]
            entry_binding_evidence: self.entry_binding_evidence,
            identity,
            source,
            actions,
            regions,
            binding_regions,
            child_regions,
            forward_regions,
            branch_forward_regions,
            nested_forward_lineages,
            bounded_forward_regions,
            bounded_continuation_regions,
            bounded_multi_continuation_regions,
            nested_forward_regions,
            binding_dependency_drops,
            distinct_auxiliary_retirements,
            auxiliary_retirements,
            distinct_auxiliary_binding_regions,
            later_auxiliary_binding_regions,
            auxiliary_sequence_regions,
            interleaved_auxiliary_regions,
            loop_invariant_lineages,
            binding_use_sets,
            binding_use_set_retirements,
            multi_binding_regions,
            auxiliary_binding_regions,
        }]
    }
}

#[cfg(test)]
mod tests;
