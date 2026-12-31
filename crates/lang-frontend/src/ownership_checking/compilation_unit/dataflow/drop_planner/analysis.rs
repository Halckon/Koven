//! One real planner traversal and its complete publication, including opt-in observations.
use super::*;
use crate::ownership_checking::{UnitDropPoint, UnitIterationCleanupAction};

pub(super) fn plan_with_observations(
    checker: &Checker<'_>,
    enabled: bool,
    loan_actions_enabled: bool,
) -> Result<Analysis, OwnershipCheckingError> {
    plan_with_named_observation(checker, enabled, loan_actions_enabled, None)
}

pub(super) fn plan_with_named_observation(
    checker: &Checker<'_>,
    enabled: bool,
    loan_actions_enabled: bool,
    direct: Option<direct_replacement::Watch>,
) -> Result<Analysis, OwnershipCheckingError> {
    let liveness = liveness::build(checker, true)?;
    let deferred: Vec<_> = liveness
        .deferred
        .iter()
        .copied()
        .map(|expression| {
            UnitOwnershipDeferredFact::new(expression, OwnershipDeferredReason::IndexPlace)
        })
        .collect();
    let mut planner = boxed_planner(checker, liveness);
    if checker.mixed_loop.is_some() {
        planner.partial_resource.mixed_loop_plans = Some(Vec::new());
    }
    {
        planner.skipped_direct = direct.as_ref().and_then(|watch| {
            Some(Box::new(super::skipped_direct::Watch {
                control: watch.outer?.control,
                holder: watch.holder,
                original: watch.formations[0],
                roots: watch.roots,
                tail: watch.tail,
                call: watch.terminal,
                result: None,
            }))
        });
    }
    if let Some(watch) = &direct
        && let direct_replacement::Completion::Continue(jump) = watch.completion
        && let Some(template) = checker.iterations.get(&watch.provider)
        && let Some(crate::ownership_checking::UnitLoanTarget::Place(source)) = template.source()
        && source.is_root()
    {
        planner.completed_continue = Some(Box::new(super::completed_continue::Watch {
            jump,
            provider: watch.provider,
            flags: source.root(),
            holder: watch.holder,
            roots: watch.roots,
            fresh: watch.formations[1],
            observed: None,
            continued: None,
        }));
    }
    if let Some(watch) = &direct
        && let direct_replacement::Completion::Break(jump) = watch.completion
        && let Some(template) = checker.iterations.get(&watch.provider)
        && let Some(crate::ownership_checking::UnitLoanTarget::Place(source)) = template.source()
        && source.is_root()
    {
        planner.completed_break = Some(Box::new(super::completed_break::Watch {
            jump,
            provider: watch.provider,
            flags: source.root(),
            holder: watch.holder,
            roots: watch.roots,
            forms: watch.formations,
            tail: watch.tail,
            terminal: watch.terminal,
            zero: false,
            start: None,
            result: None,
        }));
    }
    planner.direct_exhaustion = direct.map(Box::new);
    if let Some(ready) = super::super::finite_mode::take_ready(checker) {
        planner.arm_finite_mode(ready);
    }
    planner.owner_observation_enabled = enabled;
    planner.iteration_actions.enabled = loan_actions_enabled;
    if !checker.constant_control
        && checker.indexed_publication_obligations.is_some()
        && let [trace] = checker.borrow_results.indexed_binding_traces.as_slice()
    {
        planner.indexed_formal = indexed_formal::Site::checked(checker, trace);
    }
    {
        planner.nullable_recurrence = checker.nullable_recurrence.borrow_mut().take();
    }
    planner.run_in_place()?;
    {
        *checker.nullable_recurrence.borrow_mut() = planner.nullable_recurrence.take();
    }
    finish_analyzed_planner(*planner, deferred)
}

// Keep construction's by-value temporaries out of the traversal frame.
#[inline(never)]
fn boxed_planner<'a, 'checker>(
    checker: &'a Checker<'checker>,
    liveness: liveness::Liveness,
) -> Box<DropPlanner<'a, 'checker>> {
    Box::new(DropPlanner::new(checker, liveness))
}

/// Finalize the actual completed Planner with its original ordered sinks.
/// The caller owns route/provider coverage; this produces flat observations only.
pub(super) fn finish_analyzed_planner(
    mut planner: DropPlanner<'_, '_>,
    mut deferred: Vec<UnitOwnershipDeferredFact>,
) -> Result<Analysis, OwnershipCheckingError> {
    let checker = planner.checker;
    if checker.conditional_slots {
        // 条件槽重跑不产生专用资源凭据；那些凭据只对普通规划留下的推迟标记有效。
        planner.partial_resource = Default::default();
        planner.nullable_lexical = Default::default();
    }
    #[cfg(test)]
    super::c1_raw_join_probe::finish(&planner);
    #[cfg(test)]
    super::cb_retained_map_raw::finish(&planner);
    #[cfg(test)]
    super::lp01_return_observation::finish(&planner);
    // Edge observations belong to this planner traversal. Only a scoped caller
    // receives them; observing an edge does not grant ordinary Unit admission.
    if let (Some(capture), Some(plans)) = (
        checker.mixed_loop,
        planner.partial_resource.mixed_loop_plans.take(),
    ) {
        for (marker, plan) in plans {
            capture.observe(checker.typed, marker, plan);
        }
    }
    if let Some(assignment) = planner.common_backing.failure() {
        deferred.push(UnitOwnershipDeferredFact::new(
            assignment,
            OwnershipDeferredReason::AmbiguousClosureInstanceTransport,
        ));
        return Ok(Analysis {
            deferred,
            ..Analysis::default()
        });
    }
    let iterations = planner.iteration_plans()?;
    let finite_loop = planner.finite_mode_seal(&iterations);
    let map_iterations = planner.map_iteration_plans()?;
    let mut iteration_owner_scopes: Vec<_> = planner
        .iteration_scope_depths
        .iter()
        .flat_map(|(statement, depth)| {
            planner
                .binding_depths
                .iter()
                .map(move |(symbol, binding_depth)| {
                    (
                        *statement,
                        crate::ownership_checking::UnitDropTarget::Named(*symbol),
                        binding_depth > depth,
                    )
                })
        })
        .collect();
    iteration_owner_scopes.extend(planner.iteration_temporary_scopes.iter().copied());
    let iteration_required_exits = planner
        .iteration_exits
        .iter()
        .map(|(owner, kind, point)| (*owner, *kind, point.into_unit(checker.source_unit)))
        .collect();
    let iteration_loan_ends = planner
        .iteration_actions
        .iter()
        .filter(|(_, action)| {
            matches!(
                action,
                crate::ownership_checking::UnitIterationCleanupAction::EndCallLoan(_)
                    | crate::ownership_checking::UnitIterationCleanupAction::EndReceiverLoan(_)
                    | crate::ownership_checking::UnitIterationCleanupAction::EndCaptureLoan { .. }
            )
        })
        .map(|(point, action)| (point.into_unit(checker.source_unit), action.clone()))
        .collect();
    let when_join = planner.partial_resource.when_join.take();
    let prepared_loop_resources = std::mem::take(&mut planner.partial_resource.loop_receipts);
    let prepared_partial_resources = std::mem::take(&mut planner.partial_resource).into_receipts();
    // All markers must match before keeping any normal facts from this source.
    // A duplicate control, unmatched marker, or foreign receipt fails as before.
    let mut exact_markers = std::collections::BTreeMap::new();
    let guarded = prepared_partial_resources
        .values()
        .any(|proof| proof.guarded_complementary().is_some());
    let matched = (!guarded
        || (prepared_partial_resources.len() == 1 && prepared_loop_resources.is_empty()))
        && prepared_partial_resources.iter().all(|(control, proof)| {
            let valid = if proof
                .guarded_complementary()
                .is_some_and(|row| row.third_sibling().is_some())
            {
                proof.validates_with_constructions(*control, checker.typed, |id| {
                    checker.construction_descriptors.get(&id)
                })
            } else {
                proof.validates(*control, checker.typed)
            };
            valid
                && proof.markers().all(|marker| {
                    marker.expression().source_unit() == checker.source_unit
                        && exact_markers.insert(marker.expression(), marker).is_none()
                })
        })
        && prepared_loop_resources.iter().all(|(control, row)| {
            row.validates(*control, checker.typed, checker.parsed)
                && exact_markers.insert(*control, row.marker).is_none()
        })
        && planner.resource_deferred.len() == exact_markers.len()
        && planner
            .resource_deferred
            .iter()
            .all(|marker| exact_markers.remove(&marker.expression()) == Some(*marker));

    // A sole when marker can retain ordinary facts, but it must stay
    // deferred until the separately authenticated Refine-only intake.
    let when_observation = when_join
        .filter(|_| {
            !matched
                && deferred.is_empty()
                && prepared_partial_resources.is_empty()
                && prepared_loop_resources.is_empty()
        })
        .and_then(|candidate| candidate.seal(checker, &planner.resource_deferred, &planner.facts))
        .map(Box::new);
    let nullable_lexical_resource = if !matched
        && deferred.is_empty()
        && when_observation.is_none()
        && prepared_partial_resources.is_empty()
        && prepared_loop_resources.is_empty()
    {
        planner.seal_nullable_lexical()
    } else {
        None
    };
    if !matched && when_observation.is_none() && nullable_lexical_resource.is_none() {
        deferred.extend(planner.resource_deferred.iter().copied());
        if prepared_partial_resources.is_empty()
            && prepared_loop_resources.is_empty()
            && let Some(capture) = checker.mixed_loop
        {
            // The original source is refused by ordinary publication. For
            // this one already-authenticated common-tail borrow only, seal
            // the exact completed action point before the tape is discarded.
            let completed_outer_ends = capture
                .common_outer_end_candidate(checker.typed, &deferred)
                .and_then(|loan| {
                    let point = UnitDropPoint::CallReturn(loan.call());
                    let mut actions =
                        planner.iteration_actions.iter().filter_map(|(at, action)| {
                            (at.into_unit(checker.source_unit) == point).then_some(action)
                        });
                    if actions.next() != Some(&UnitIterationCleanupAction::EndCallLoan(loan))
                        || actions.next().is_some()
                    {
                        return None;
                    }
                    Some(planner.direct_call_unwinds().0)
                });
            capture.record_rejected_evidence(
                checker.typed,
                &deferred,
                completed_outer_ends,
                || {
                    planner
                        .facts
                        .iter()
                        .copied()
                        .map(|fact| fact.into_unit(checker.source_unit))
                        .collect()
                },
                || {
                    let mut aliases = planner.alias_cleanup.complete.into_values().flatten();
                    let alias = aliases.next()?;
                    if aliases.next().is_some() {
                        return None;
                    }
                    let sealed = crate::ownership_checking::UnitConditionalAliasCleanup::new(alias);
                    (sealed.preformed().is_some()
                        && sealed.skipped_holders().is_some()
                        && sealed.alias_statement().is_none()
                        && sealed.prefix().is_none()
                        && sealed.view_end().is_some())
                    .then_some(sealed)
                },
            );
        }
        return Ok(Analysis {
            owner_observations: planner.owner_observations,
            deferred,
            ..Analysis::default()
        });
    }
    // No existing alternate lane may claim evidence while this new boundary
    // is deferred. Keep these original ResourceLifetime markers in recovery.
    deferred.extend(prepared_loop_resources.values().map(|row| row.marker));
    deferred.extend(when_observation.iter().map(|row| row.marker));
    deferred.extend(nullable_lexical_resource.iter().map(|row| row.marker()));
    let direct_shared = planner.direct_exhaustion.take().and_then(|watch| {
        let mut receipt = watch.result?.ok()?;
        receipt.seal_reader_returns(&planner.iteration_actions)?;
        if let Some(outer) = watch.outer {
            let skipped = planner.skipped_direct.take()?.result?.ok()?;
            receipt.seal_scoped_skip(outer, skipped)?;
        }
        let projection = receipt.inspect_mirror(&planner)?;
        Some(Box::new((receipt, projection)))
    });
    let (direct_call_loan_ends, temporary_argument_unwinds) = planner.direct_call_unwinds();
    let borrow_call_prefix_ends = planner.borrow_call_prefix_ends();
    let exclusive_call_prefix_ends = planner.exclusive_call_prefix_ends();
    let receiver_call_prefix_ends = planner.receiver_call_prefix_ends();
    let receiver_call_return_ends = planner.iteration_actions.receiver_return_ends();
    let borrow_call_handoffs = planner.iteration_actions.borrow_handoffs();
    let borrow_ends = planner.iteration_actions.borrow_binding_ends();
    let borrow_call_transports = planner.iteration_actions.consumer_transports();
    let return_borrow_retirements = planner.return_borrow_retirements();
    let borrow_forward_transports = planner.iteration_actions.forward_transports();
    let drops: Vec<_> = std::mem::take(&mut planner.facts)
        .into_iter()
        .map(|fact| fact.into_unit(checker.source_unit))
        .collect();
    if let Some(capture) = checker.mixed_loop
        && !checker.constant_control
        && deferred.is_empty()
        && checker.checker_deferred.is_empty()
        && checker.diagnostics.is_empty()
        && let Some(receipt) = planner
            .private_list_iteration
            .complete(checker, &iterations, &drops)
    {
        capture.observe_private_list_iteration(receipt);
    }
    let map_callback_choices = planner.sealed_map_choices(&drops);
    let paired_range_retirements = planner.paired_range_retirements(&drops);
    if deferred.is_empty() && checker.diagnostics.is_empty() && checker.checker_deferred.is_empty()
    {
        for scope in checker.same_backing_ranges.values() {
            scope.seal(
                checker
                    .paired_guard_receipts
                    .get(&scope.consumer())
                    .copied(),
            );
        }
    }
    let conditional_range_seals = planner.seal_conditional_ranges(&drops);
    let conditional_receiver_drops = planner
        .conditional_receiver_facts
        .into_iter()
        .map(|fact| fact.into_unit(checker.source_unit))
        .collect();
    let guarded_capture_inputs = planner
        .guarded_teardown
        .complete
        .into_iter()
        .filter_map(|(control, plan)| {
            let plan = plan?;
            let pair = checker.guarded_capture_inputs.get(&control)?.as_ref()?;
            (plan.control == pair.site.control
                && plan.arms[0].formation != plan.arms[1].formation
                && plan.arms[0].drops == plan.arms[1].drops
                && plan.arms[0].retirement.as_ref() == pair.retirement.as_ref()
                && plan.arms[0].retirement.is_some()
                && plan.arms[1].retirement.is_none())
            .then(|| guarded_teardown::Receipt {
                pair: pair.clone(),
                plan,
            })
        })
        .collect();
    let nested_range = planner
        .nested_range_seal
        .take()
        .and_then(|(call, binding, receipt)| {
            use std::collections::btree_map::Entry;
            match planner.nested_return_seals.entry(call) {
                Entry::Vacant(slot) => {
                    slot.insert(true);
                    Some((binding, receipt))
                }
                Entry::Occupied(mut slot) => {
                    slot.insert(false);
                    None
                }
            }
        });
    Ok(Analysis {
        indexed_lexical_addresses: planner.indexed_lexical_addresses,
        lexical_alias_replacements: planner.lexical_replacement.complete,
        nested_range,
        nested_return_seals: planner
            .nested_return_seals
            .into_iter()
            .filter_map(|(key, unique)| unique.then_some(key))
            .collect(),
        direct_shared,
        finite_loop,
        common_backing_choices: planner.common_backing.into_receipts(),
        mixed_owned_wrappers: planner.mixed_owned_wrappers,
        mixed_break_completed: planner.mixed_break_completed,
        comma_when: planner.comma_when.into_receipts(),
        alternative_terminals: planner.alternative_terminals,
        thin_owned_deliveries: planner
            .thin_owned_deliveries
            .into_values()
            .flatten()
            .collect(),
        pending_owned_aborts: planner.pending_owned_abort.into_plans(),
        replacement_choices: planner
            .replacement_choice
            .complete
            .into_values()
            .flatten()
            .collect(),
        previous_picks: planner
            .alias_cleanup
            .previous_pick
            .complete
            .into_values()
            .flatten()
            .collect(),
        owned_conditional_aliases: planner
            .alias_cleanup
            .owning
            .complete
            .into_values()
            .flatten()
            .collect(),
        nested_callable_choices: planner
            .alias_cleanup
            .nested
            .complete
            .into_values()
            .flatten()
            .collect(),
        conditional_aliases: planner
            .alias_cleanup
            .complete
            .into_values()
            .flatten()
            .collect(),
        retained_aliases: planner
            .alias_cleanup
            .retained_complete
            .into_values()
            .flatten()
            .collect(),
        retained_map_choices: planner.alias_cleanup.retained_map.projected(),
        #[cfg(test)]
        retained_map_proofs: planner.alias_cleanup.retained_map.complete,
        map_callback_choices,
        callback_prefixes: planner
            .callback_cleanup
            .complete
            .into_values()
            .flatten()
            .collect(),
        named_callable_prefixes: planner
            .named_callable_cleanup
            .complete
            .into_values()
            .flatten()
            .collect(),
        computed_callee_retirements: planner
            .computed_callee
            .complete
            .into_values()
            .flatten()
            .collect(),
        vpl01: planner.vpl01.finish(),
        guarded_capture_inputs,
        owner_observations: planner.owner_observations,
        loan_action_observations: planner
            .iteration_actions
            .finish(checker.source_unit, checker.parsed.source_id()),
        direct_call_loan_ends,
        temporary_argument_unwinds,
        string_clone_loan_ends: planner.string_clone_loan_ends,
        borrow_call_prefix_ends,
        borrow_call_handoffs,
        borrow_call_transports,
        return_borrow_retirements,
        paired_range_retirements,
        conditional_range_seals,
        borrow_binding_transports: planner.borrow_binding_transports,
        borrow_forward_transports,
        exclusive_call_prefix_ends,
        receiver_call_prefix_ends,
        receiver_call_return_ends,
        no_carry: planner.no_carry_exit.finish(borrow_ends),
        iteration_conditional_scopes: planner.iteration_conditional_scopes,
        iteration_owner_scopes,
        iteration_loan_ends,
        iterations,
        map_iterations,
        iteration_required_exits,
        drops,
        conditional_receiver_drops,
        conditional_owners: planner.conditional_owner.facts,
        deferred,
        when_observation,
        nullable_lexical_resource,
        prepared_partial_resources,
        prepared_loop_resources,
    })
}
