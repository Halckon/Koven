//! Final projections from the action source and its validated links.

use super::*;

impl ActionSource {
    pub(super) fn finish_observations(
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
        let indexed_local_drops = self.finish_indexed_local_drops(&binding_links, source, file);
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
                Record::BorrowHandoffCommitted(fact) | Record::IndexedLocalHandoff(fact, _) => {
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
                            transaction: *transaction,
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
            indexed_local_drops,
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
