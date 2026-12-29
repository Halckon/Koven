//! Source-qualified body-local call ownership dataflow.
mod assignment;
pub(super) mod borrow_binding;
mod borrow_call_admission;
mod borrow_call_use;
mod borrow_cursor;
mod borrow_result;
mod call_contract;
mod callable_provenance;
pub(super) mod callback_prefix;
mod checker_init;
mod closure;
#[cfg(test)]
mod closure_lifecycle_probe;
mod construction;
mod loan_producers;
mod loop_borrow_source;
mod loop_spans;
mod nested_borrow_return;
mod neutral_guard;
pub(super) mod replacement_choice;
#[cfg(test)]
use construction::collect_construction_descriptors;
mod computed_callee;
pub(super) mod conditional_alias;
mod container;
mod control;
pub(super) mod drop_planner;
mod index_receiver;
mod indexed_borrow_correlation;
mod indexed_caller_identity;
mod indexed_copy_field;
pub use drop_planner::alternative_terminal_lane::Plan as AlternativeOwnedTerminalPlan;
mod element_field_read;
mod element_read;
mod elvis;
mod escape_witness;
mod flow;
mod formed_publication;
use formed_publication::span_key;
#[cfg(test)]
mod formed_tests;
mod fresh_list_body;
mod guarded_capture_incoming;
mod inline_range_custody;
mod iteration;
mod list_forms;
mod liveness;
mod loop_capture;
mod loop_carried_capture;
mod map;
mod map_iteration_source;
mod missing_name_receiver;
pub(super) mod named_callable_prefix;
mod named_cleanup_scope;
mod named_direct;
mod no_carry;
mod no_carry_prefix;
mod non_null_assertion;
mod nullable_when;
mod ownership_primitive;
mod place_access;
use place_access::add_parameter_label;
mod places;
mod range_construction;
mod rc;
mod receiver;
#[cfg(any(test, feature = "loan-observation-test-support"))]
mod research;
#[cfg(any(test, feature = "loan-observation-test-support"))]
mod research_body;
#[cfg(any(test, feature = "loan-observation-test-support"))]
mod research_consumer;
#[cfg(any(test, feature = "loan-observation-test-support"))]
mod research_zero;
mod resource_state;
pub(super) mod rotation_candidate;
mod scope_escape;
mod sequential_membership;
use receiver::ReceiverContext;
pub(super) mod conditional_break;
pub(super) mod finite_mode;
mod loop_control;
mod short_circuit;
mod string;
mod thin_relay_index;
mod traversal;
use super::{
    LoanKind, OwnershipBindingKind, OwnershipCheckingError, Transferability,
    UnitCallArgumentOwnershipContract, UnitCallArgumentOwnershipKind,
    UnitCallReceiverOwnershipContract, UnitClosureCaptureDescriptor, UnitClosureDescriptor,
    UnitConditionalReceiverDeliveryFact, UnitConditionalReceiverDropFact,
    UnitConstructionOwnershipPlan, UnitDropFact, UnitLoanFact, UnitLoanTarget,
    UnitNonNullAssertionOwnershipPlan, UnitOwnershipBindingDescriptor, UnitOwnershipDeferredFact,
    UnitOwnershipPlace, UnitRcOwnershipEffect, UnitReceiverOwnershipFact,
    UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget, UnitValueDeliveryFact,
};
use crate::{
    ast::{ExpressionId, ItemId},
    diagnostic::{Diagnostic, DiagnosticCode, Severity, codes},
    name_resolution::{
        CompilationUnitNames, DeclarationId, SourceUnitId, SourceUnitInput, SymbolKind,
        UnitReferenceTarget, UnitSymbolId, ordered_unit_diagnostics,
    },
    parser::{NameMarker, ParsedFile, VariableKind},
    source::{SourceMap, Span},
    type_checking::{
        CompilationUnitTypes, Copyability, ExpressionCategory, UnitConstructionDescriptor,
        UnitExpressionId, UnitTypeId,
    },
};
use flow::{
    AccessKind, ActiveLoan, ActiveLoanOwner, ActiveLoanTarget, ExpressionUse, Flows, State,
    merge_state,
};
use std::collections::{BTreeMap, BTreeSet};

mod result;
pub(super) use result::Analysis;
mod inputs;
pub use drop_planner::conditional_custody::Seal as ConditionalRangeCustody;
use inputs::Codes;
pub(super) use inputs::{CallInputs, ClosureInputs};
type ConstructionDescriptors =
    BTreeMap<SourceUnitId, BTreeMap<UnitExpressionId, UnitConstructionDescriptor>>;
#[allow(clippy::too_many_arguments)]
pub(super) fn analyze(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
    constant_control: bool,
    bindings: &BTreeMap<UnitSymbolId, UnitOwnershipBindingDescriptor>,
    call_inputs: CallInputs<'_>,
    closure_inputs: ClosureInputs<'_>,
    #[cfg(test)] finite_policy: super::finite_route::TestPolicy,
) -> Result<Analysis, OwnershipCheckingError> {
    let mut finite = None;
    let mut conditional_break_pending = None;
    let conditional_break =
        (!constant_control && closure_inputs.named_direct && !closure_inputs.captures.is_empty())
            .then(|| conditional_break::Candidate::select(inputs, names))
            .flatten();
    let construction_descriptors = construction::collect_validated(inputs, names, typed)?;
    let use_after_move_code = codes::catalog()?.resolve(codes::USE_AFTER_MOVE)?;
    let partial_move_code = codes::catalog()?.resolve(codes::PARTIAL_MOVE)?;
    let borrowed_move_code = codes::catalog()?.resolve(codes::MOVE_FROM_BORROWED_BINDING)?;
    let loan_conflict_code = codes::catalog()?.resolve(codes::LOAN_CONFLICT)?;
    let immutable_inout_code = codes::catalog()?.resolve(codes::IMMUTABLE_INOUT_PLACE)?;
    let container_element_move_code =
        codes::catalog()?.resolve(codes::MOVE_FROM_CONTAINER_ELEMENT)?;
    let borrowed_closure_escape_code = codes::catalog()?.resolve(codes::BORROWED_CLOSURE_ESCAPE)?;
    let illegal_owned_capture_code = codes::catalog()?.resolve(codes::ILLEGAL_OWNED_CAPTURE)?;
    let non_transferable_delivery_code =
        codes::catalog()?.resolve(codes::NON_TRANSFERABLE_DELIVERY)?;
    let mut callable_sources = callable_provenance::Collection::default();
    let mut diagnostics = Vec::new();
    let mut same_backing_ranges = Vec::new();
    let mut formed_owned_locals = Vec::new();
    let mut constant_materializations = Vec::new();
    let mut short_circuits = Vec::new();
    let mut entered_calls = std::collections::BTreeSet::new();
    let mut interpolation_evaluations = BTreeMap::new();
    let mut call_dispatch = BTreeMap::new();
    let mut completed_arguments = std::collections::BTreeSet::new();
    let mut visited_lambdas = std::collections::BTreeSet::new();
    let mut owner_observations = Vec::new();
    let mut borrow_call_prefix_ends = Vec::new();
    let mut borrow_call_handoffs = Vec::new();
    let mut borrow_call_transports = Vec::new();
    let mut conditional_range_seals = Vec::new();
    let mut paired_range_retirements = Vec::new();
    let mut return_borrow_retirements = Vec::new();
    let mut borrow_binding_transports = Vec::new();
    let mut isolated_indexed_retirements = Vec::new();
    let mut indexed_publication_obligations = Vec::new();
    let probe_indexed_local = closure_inputs.indexed_local_probe && !constant_control;
    let use_indexed_replay = !probe_indexed_local;
    let mut borrow_forward_transports = Vec::new();
    let mut loan_action_observations = Vec::new();
    let mut direct_call_loan_ends = Vec::new();
    let mut temporary_argument_unwinds = drop_planner::TemporaryArgumentUnwinds::default();
    let mut string_clone_loan_ends = Vec::new();
    let mut exclusive_call_prefix_ends = Vec::new();
    let mut receiver_call_prefix_ends = Vec::new();
    let mut receiver_call_return_ends = Vec::new();
    let mut loans = Vec::new();
    let mut value_deliveries = Vec::new();
    let mut receiver_facts = Vec::new();
    let mut conditional_receiver_deliveries = Vec::new();
    let mut rc_effects = Vec::new();
    let mut box_shared_arguments = BTreeMap::new();
    let mut construction_plans = Vec::new();
    let mut non_null_assertions = Vec::new();
    let mut nullable_whens = Vec::new();
    let mut ownership_primitives = Vec::new();
    let mut field_replacements = Vec::new();
    let mut borrow_return_origins = Vec::new();
    let mut no_carry = super::loop_no_carry::CompletedNoCarry::default();
    let mut nested_ranges = BTreeMap::new();
    let mut borrow_results = crate::ownership_checking::borrow_result::UnitBorrowResults::default();
    let mut mixed_break_candidates = Vec::new();
    let (list_forms, mut mixed_wrapper_candidates) = (Default::default(), Vec::new());
    let mut comma_when = Vec::new();
    let mut alternative_terminals = Vec::new();
    let mut thin_owned_deliveries = Vec::new();
    let mut pending_owned_aborts = Vec::new();
    let mut common_backing_choices = Vec::new();
    let mut replacement_choices = Vec::new();
    let mut previous_picks = Vec::new();
    let mut owned_conditional_aliases = Vec::new();
    let mut nested_callable_choices = Vec::new();
    let mut conditional_aliases = Vec::new();
    let mut retained_aliases = Vec::new();
    let mut map_choices = result::MapChoices::default();
    let mut callback_prefixes = Vec::new();
    let mut named_callable_prefixes = Vec::new();
    let mut computed_callee_retirements = Vec::new();
    let mut guarded_capture_inputs = Vec::new();
    let mut drops = Vec::new();
    let mut iterations = Vec::new();
    let mut map_iterations = Vec::new();
    let mut map_iteration_templates = Vec::new();
    let mut iteration_conditional_scopes = Vec::new();
    let mut iteration_owner_scopes = Vec::new();
    let mut iteration_loan_ends = Vec::new();
    let mut iteration_templates = Vec::new();
    let mut iteration_required_exits = Vec::new();
    let mut conditional_receiver_drops = Vec::new();
    let mut deferred = Vec::new();
    let mut indexed_copy_reads = BTreeMap::new();
    let (mut when_observation, mut nullable_lexical_resource) = (None, None);
    let mut prepared_partial_resources = BTreeMap::new();
    let mut prepared_loop_resources = BTreeMap::new();
    let capture_index = closure::capture_index(closure_inputs.captures, typed);
    let finite_enabled = !constant_control && !capture_index.is_empty();
    let finite_candidate = finite_mode::select_if_needed(inputs, names, finite_enabled);
    let mut named_direct = named_direct::Collection::default();
    let mut rotation = rotation_candidate::Observation::select(
        inputs,
        names,
        finite_enabled,
        closure_inputs.rotation,
    );
    let empty_construction_descriptors = BTreeMap::new();
    let field_kinds = traversal::collect_field_mutability(inputs, names)?;
    let range_producers =
        crate::ownership_checking::range_producer::collect_unit(sources, inputs, names, typed)?;
    // 整个数据流分析只借用同一份类型产物。诊断和 deferred 仍在各发布点重新判断。
    let type_facts_valid = typed.has_valid_type_facts();
    let mut parsed_sources = std::collections::HashMap::new();
    for input in inputs {
        parsed_sources
            .entry(input.source_id())
            .or_insert(input.parsed());
    }
    // Index once per Unit, not per source/callback; ambiguous rows never nominate a site.
    let mut map_sites = BTreeMap::new();
    for (index, descriptor) in typed.map_with_values().iter().enumerate() {
        let call = descriptor.expression();
        map_sites
            .entry(call.source_unit())
            .or_insert_with(BTreeMap::new)
            .entry(call)
            .and_modify(|prior| *prior = None)
            .or_insert(Some(index));
    }
    let relay_roots = std::cell::OnceCell::new();
    for source in names.index().source_units() {
        let parsed = parsed_sources.get(&source.source_id()).copied().ok_or(
            OwnershipCheckingError::InvalidUnitSource {
                source_unit: source.id().index(),
            },
        )?;
        let mut checker = Checker::new(
            sources,
            parsed,
            source.id(),
            names,
            typed,
            bindings,
            &field_kinds,
            call_inputs.arguments,
            call_inputs.receivers,
            &capture_index,
            closure_inputs.closures,
            closure_inputs.transferabilities,
            construction_descriptors
                .get(&source.id())
                .unwrap_or(&empty_construction_descriptors),
            Codes {
                use_after_move: use_after_move_code,
                partial_move: partial_move_code,
                borrowed_move: borrowed_move_code,
                loan_conflict: loan_conflict_code,
                immutable_inout: immutable_inout_code,
                container_element_move: container_element_move_code,
                borrowed_closure_escape: borrowed_closure_escape_code,
                illegal_owned_capture: illegal_owned_capture_code,
                non_transferable_delivery: non_transferable_delivery_code,
            },
            &mut diagnostics,
            &mut loans,
            &mut value_deliveries,
            &mut receiver_facts,
            &mut conditional_receiver_deliveries,
            &mut rc_effects,
            &mut construction_plans,
            &mut non_null_assertions,
            &mut callable_sources,
        )?;
        checker.callback_prefix.map_sites = map_sites.remove(&source.id()).unwrap_or_default();
        checker.list_forms = Some(&list_forms);
        checker.parsed_sources = Some(&parsed_sources);
        checker.unit_relay_roots = Some(&relay_roots);
        checker.constant_control = constant_control;
        {
            checker.mixed_loop = closure_inputs.mixed_loop;
        }
        checker.range_producers = range_producers.clone();
        checker.test_state.named_direct_requested =
            closure_inputs.named_direct && !constant_control;
        rotation.arm(&mut checker);
        finite_mode::arm(
            &mut checker,
            finite_candidate,
            #[cfg(test)]
            finite_policy,
        );
        conditional_break::arm(&mut checker, conditional_break);
        drop_planner::nested_shared::arm(&mut checker, closure_inputs.marker_reader.as_ref());
        if let Some(request) = closure_inputs.nullable_recurrence {
            request.arm(&mut checker);
        }
        if probe_indexed_local {
            checker.indexed_publication_obligations = Some(Vec::new());
        }
        let mut drop_analysis = checker.run_with_type_validity(type_facts_valid)?;
        if let Some(pending) = checker.indexed_publication_obligations.take() {
            indexed_publication_obligations.extend(pending);
        }
        // The exact producer refusal prevents the ordinary planner,
        // including when the producer and caller share a source. Collect
        // only the independently checked caller's retirement in a private
        // lane; the Unit diagnostic is neither removed nor reordered.
        let mut indexed_producers = borrow_results
            .indexed_return_traces
            .iter()
            .chain(&checker.borrow_results.indexed_return_traces);
        if use_indexed_replay
            && let (Some(producer), None) = (indexed_producers.next(), indexed_producers.next())
            && let [caller] = checker.borrow_results.indexed_binding_traces.as_slice()
            && caller.callee == producer.declaration
            && caller.caller != producer.item
            && super::indexed_borrow_preparation::matches_only_producer_refusal(
                checker.diagnostics,
                *producer,
            )
            && let Some(retirement) = drop_planner::capture_indexed_caller(&checker, caller)
        {
            isolated_indexed_retirements.push(retirement);
        }
        if let Some(request) = closure_inputs.nullable_recurrence {
            request.collect(&mut checker);
        }
        fresh_list_body::settle(&mut checker, &mut drop_analysis)?;
        if let Some(plan) = checker.test_state.conditional_break_pending.take() {
            debug_assert!(
                conditional_break_pending.is_none(),
                "only one qualified collector can be armed"
            );
            conditional_break_pending = Some(plan);
        }
        let selected = finite_mode::settle(
            &mut checker,
            &mut drop_analysis,
            #[cfg(test)]
            finite_policy,
        )?;
        finite = selected.or(finite);
        rotation.retain(&mut checker);
        named_direct.retain(&mut checker);
        same_backing_ranges.extend(
            checker
                .same_backing_ranges
                .values()
                .filter_map(|scope| scope.take_sealed()),
        );
        common_backing_choices.extend(drop_analysis.common_backing_choices.into_iter().map(
            |mut receipt| {
                for (ordinal, _) in &mut receipt.rows {
                    *ordinal += drops.len();
                }
                receipt
            },
        ));
        replacement_choices.extend(drop_analysis.replacement_choices);
        previous_picks.extend(drop_analysis.previous_picks);
        mixed_wrapper_candidates.extend(drop_analysis.mixed_owned_wrappers);
        mixed_break_candidates.extend(drop_analysis.mixed_break_completed);
        comma_when.extend(drop_analysis.comma_when);
        alternative_terminals.extend(drop_analysis.alternative_terminals);
        owned_conditional_aliases.extend(drop_analysis.owned_conditional_aliases);
        thin_owned_deliveries.extend(drop_analysis.thin_owned_deliveries);
        pending_owned_aborts.extend(drop_analysis.pending_owned_aborts);
        no_carry.extend(checker.finish_no_carry_proofs(&drop_analysis.no_carry)?);
        nullable_whens.extend(checker.nullable_whens.finish()?);
        formed_owned_locals.extend(checker.formed_owned_locals);
        map_iteration_templates.extend(checker.map_iterations.into_values());
        map_iterations.extend(drop_analysis.map_iterations);
        iteration_templates.extend(checker.iterations.into_values());
        iterations.extend(drop_analysis.iterations);
        iteration_conditional_scopes.extend(drop_analysis.iteration_conditional_scopes);
        iteration_owner_scopes.extend(drop_analysis.iteration_owner_scopes);
        iteration_loan_ends.extend(drop_analysis.iteration_loan_ends);
        iteration_required_exits.extend(drop_analysis.iteration_required_exits);
        short_circuits.extend(checker.short_circuits.into_values());
        entered_calls.extend(checker.entered_calls);
        super::super::callable_provenance::merge_interpolation_evaluations(
            &mut interpolation_evaluations,
            checker.interpolation_evaluations.into_values(),
        );
        call_dispatch.extend(checker.call_dispatch);
        completed_arguments.extend(checker.completed_arguments);
        visited_lambdas.extend(checker.visited_lambdas);
        constant_materializations.extend(checker.constant_materializations.into_values());
        owner_observations.extend(drop_analysis.owner_observations);
        loan_action_observations.extend(drop_analysis.loan_action_observations);
        direct_call_loan_ends.extend(drop_analysis.direct_call_loan_ends);
        temporary_argument_unwinds.extend(drop_analysis.temporary_argument_unwinds);
        string_clone_loan_ends.extend(drop_analysis.string_clone_loan_ends);
        borrow_call_handoffs.extend(drop_analysis.borrow_call_handoffs);
        borrow_call_transports.extend(drop_analysis.borrow_call_transports);
        conditional_range_seals.extend(drop_analysis.conditional_range_seals);
        paired_range_retirements.extend(drop_analysis.paired_range_retirements);
        return_borrow_retirements.extend(drop_analysis.return_borrow_retirements);
        borrow_binding_transports.extend(drop_analysis.borrow_binding_transports);
        borrow_forward_transports.extend(drop_analysis.borrow_forward_transports);
        borrow_call_prefix_ends.extend(drop_analysis.borrow_call_prefix_ends);
        exclusive_call_prefix_ends.extend(drop_analysis.exclusive_call_prefix_ends);
        receiver_call_prefix_ends.extend(drop_analysis.receiver_call_prefix_ends);
        receiver_call_return_ends.extend(drop_analysis.receiver_call_return_ends);
        if !checker.indexed_copy_reads.is_empty() {
            let mut unique_named_drops = BTreeMap::new();
            for fact in &drop_analysis.drops {
                if let super::UnitDropTarget::Named(root) = fact.target() {
                    let exact = (!fact.is_conditional_temporary()).then_some(fact.point());
                    unique_named_drops
                        .entry(root)
                        .and_modify(|previous| *previous = None)
                        .or_insert(exact);
                }
            }
            for (&member, &root) in &checker.indexed_copy_reads {
                if unique_named_drops.get(&root)
                    == Some(&Some(super::UnitDropPoint::AfterExpression(member)))
                    && !indexed_copy_reads.contains_key(&member)
                {
                    indexed_copy_reads.insert(member, root);
                } else {
                    deferred.push(super::UnitOwnershipDeferredFact::new(
                        member,
                        crate::ownership_checking::OwnershipDeferredReason::IndexPlace,
                    ));
                }
            }
        }
        drops.extend(drop_analysis.drops);
        nested_callable_choices.extend(drop_analysis.nested_callable_choices);
        conditional_aliases.extend(drop_analysis.conditional_aliases);
        retained_aliases.extend(drop_analysis.retained_aliases);
        map_choices.append(
            drop_analysis.retained_map_choices,
            drop_analysis.map_callback_choices,
        );
        callback_prefixes.extend(drop_analysis.callback_prefixes);
        named_callable_prefixes.extend(drop_analysis.named_callable_prefixes);
        computed_callee_retirements.extend(drop_analysis.computed_callee_retirements);
        guarded_capture_inputs.extend(drop_analysis.guarded_capture_inputs);
        conditional_receiver_drops.extend(drop_analysis.conditional_receiver_drops);
        deferred.extend(drop_analysis.deferred);
        when_observation = when_observation.or(drop_analysis.when_observation);
        nullable_lexical_resource =
            nullable_lexical_resource.or(drop_analysis.nullable_lexical_resource);
        prepared_partial_resources.extend(drop_analysis.prepared_partial_resources);
        prepared_loop_resources.extend(drop_analysis.prepared_loop_resources);
        deferred.extend(checker.checker_deferred);
        ownership_primitives.extend(checker.ownership_primitives);
        field_replacements.extend(checker.field_replacements);
        borrow_return_origins.extend(checker.borrow_return_origins);
        box_shared_arguments.extend(checker.box_shared_arguments);
        borrow_results.append_checked_source(checker.borrow_results);
        borrow_results.ends.extend(drop_analysis.no_carry.ends);
        if let Some((binding, receipt)) = drop_analysis.nested_range {
            nested_ranges.insert(binding, receipt);
        }
        borrow_results
            .lexical_alias_replacements
            .extend(drop_analysis.lexical_alias_replacements);
    }
    // Correlate ordinary facts first. A diagnostic replay may supply ends
    // only to the recovery lane; never use those ends for a staged obligation.
    let has_replay_ends =
        use_indexed_replay && !constant_control && !isolated_indexed_retirements.is_empty();
    borrow_results.indexed_continuities = if constant_control || has_replay_ends {
        Vec::new()
    } else {
        indexed_borrow_correlation::collect(&borrow_results)
    };
    let indexed_local_stage = match indexed_publication_obligations.as_slice() {
        [obligation] if probe_indexed_local && diagnostics.is_empty() && deferred.is_empty() => {
            super::indexed_borrow_preparation::prepare_ordinary_local(
                typed,
                obligation.producer_trace(),
                &borrow_results,
                (&drops, &loan_action_observations),
                |call| entered_calls.contains(&call) && call_dispatch.get(&call) == Some(&true),
                borrow_binding_transports.iter(),
                super::indexed_borrow_preparation::IndexedLocalSource {
                    names,
                    parsed_caller: |caller: crate::type_checking::UnitItemId| {
                        names
                            .index()
                            .source_units()
                            .get(caller.source_unit().index())
                            .and_then(|source| parsed_sources.get(&source.source_id()))
                            .copied()
                    },
                    constructions: &construction_plans,
                    formed_owned_locals: &formed_owned_locals,
                },
            )
        }
        _ => None,
    };
    if has_replay_ends {
        borrow_results.indexed_continuities = indexed_borrow_correlation::collect_with_ends(
            &borrow_results,
            isolated_indexed_retirements
                .iter()
                .map(|retirement| &retirement.end),
        );
    }
    // Resolve a completed, exact typed obligation before diagnostics are emitted.
    // The normal Final and the read-only probe run in distinct modes; neither
    // can turn an existing rejected product into success.
    let (indexed_local_stage, indexed_publication_obligations, checked_indexed_local) =
        if closure_inputs.publish_checked_indexed_local
            && let Some(proof) = indexed_local_stage.as_ref()
            && let [obligation] = indexed_publication_obligations.as_slice()
            && proof.proves(obligation.producer_trace())
            && diagnostics.is_empty()
            && deferred.is_empty()
        {
            (None, Vec::new(), indexed_local_stage)
        } else {
            (indexed_local_stage, indexed_publication_obligations, None)
        };
    for obligation in indexed_publication_obligations {
        diagnostics.push(obligation.refusal(sources)?);
    }
    let finite = finite.and_then(|row| row.publish(&mut diagnostics, deferred.is_empty()));
    let rotation = rotation.finish(typed, &mut diagnostics, &deferred);
    let named_direct = named_direct.finish(typed, &mut diagnostics, &deferred);
    let conditional_break_pending = conditional_break_pending.and_then(|pending| {
        pending.veto_or_keep(&mut diagnostics, deferred.is_empty() && type_facts_valid)
    });
    // Once all sources have contributed, a sole sealed when obligation or
    // covered prepared loop resource markers must not erase unrelated ordinary
    // facts (such as standard library range_uses required by iterations_are_valid).
    // Keep the original markers visible to every alternate intake and to raw
    // analysis consumers.
    let when_observation = when_observation.filter(|row| {
        diagnostics.is_empty()
            && type_facts_valid
            && prepared_partial_resources.is_empty()
            && prepared_loop_resources.is_empty()
            && deferred.as_slice() == [row.marker]
    });
    let nullable_lexical_resource = nullable_lexical_resource.filter(|row| {
        diagnostics.is_empty()
            && type_facts_valid
            && when_observation.is_none()
            && prepared_partial_resources.is_empty()
            && prepared_loop_resources.is_empty()
            && rotation.is_none()
            && named_direct.is_none()
            && finite.is_none()
            && conditional_break_pending.is_none()
            && deferred.as_slice() == [row.marker()]
    });
    let covered_loop_resources = diagnostics.is_empty()
        && type_facts_valid
        && prepared_partial_resources.is_empty()
        && !prepared_loop_resources.is_empty()
        && deferred.len() == prepared_loop_resources.len()
        && deferred.iter().all(|marker| {
            prepared_loop_resources
                .get(&marker.expression())
                .is_some_and(|row| row.marker == *marker)
        });
    let ordinary_deferred = if when_observation.is_some()
        || nullable_lexical_resource.is_some()
        || covered_loop_resources
    {
        &[][..]
    } else {
        deferred.as_slice()
    };
    if !diagnostics.is_empty() || !ordinary_deferred.is_empty() || !type_facts_valid {
        same_backing_ranges.clear();
    }
    let diagnostics: Vec<Diagnostic> =
        ordered_unit_diagnostics(sources, names.index().source_units(), &diagnostics)?
            .into_iter()
            .cloned()
            .collect();
    if !ordinary_deferred.is_empty() {
        conditional_receiver_deliveries.clear();
    }
    if !ordinary_deferred.is_empty() || !diagnostics.is_empty() || !type_facts_valid {
        indexed_copy_reads.clear();
    }
    field_replacements.sort_by_key(|plan| plan.descriptor().expression());
    field_replacements.dedup_by_key(|plan| plan.descriptor().expression());
    ownership_primitives.sort_by_key(|plan| plan.descriptor().expression());
    ownership_primitives.dedup_by_key(|plan| plan.descriptor().expression());
    non_null_assertions.sort_by_key(|plan| plan.descriptor().expression());
    non_null_assertions.dedup_by_key(|plan| plan.descriptor().expression());
    constant_materializations.sort_by_key(|plan| plan.descriptor.expression());
    short_circuits.sort_by_key(|plan| plan.expression);
    let prepare_rejected_indexed = || {
        (!constant_control && deferred.is_empty())
            .then(|| {
                super::indexed_borrow_preparation::prepare(
                    typed,
                    &diagnostics,
                    &borrow_results,
                    &drops,
                    |call| entered_calls.contains(&call) && call_dispatch.get(&call) == Some(&true),
                    borrow_binding_transports
                        .iter()
                        .map(super::indexed_borrow_preparation::Retirement::Ordinary)
                        .chain(isolated_indexed_retirements.iter().map(|retirement| {
                            super::indexed_borrow_preparation::Retirement::Isolated(
                                &retirement.transport,
                                retirement.source_owner_drop,
                            )
                        })),
                )
            })
            .flatten()
    };
    let indexed_borrow_preparation = if probe_indexed_local {
        indexed_local_stage.map(|pair| pair.into_diagnostic_observation())
    } else {
        prepare_rejected_indexed()
    };
    let indexed_borrow_preparation = indexed_borrow_preparation.map(|mut preparation| {
        if probe_indexed_local {
            return preparation;
        }
        if let Some(parsed) = names
            .index()
            .source_units()
            .get(preparation.caller().source_unit().index())
            .and_then(|source| parsed_sources.get(&source.source_id()))
        {
            preparation.retain_local_constructions(names, parsed, typed, &construction_plans);
        }
        preparation
    });
    let indexed_borrow_preparation = indexed_borrow_preparation.filter(|preparation| {
        !probe_indexed_local || (deferred.is_empty() && preparation.has_ordinary_local_contract())
    });
    let callable_provenance = if diagnostics.is_empty() && type_facts_valid {
        callable_provenance::finish(
            &callable_sources,
            typed,
            &capture_index,
            entered_calls,
            interpolation_evaluations,
            call_dispatch,
            completed_arguments,
        )
    } else {
        Default::default()
    };
    let (mixed_owned_wrappers, mixed_owned_breaks) = drop_planner::mixed_owned_wrapper::seal_all(
        mixed_wrapper_candidates,
        mixed_break_candidates,
        &callable_provenance,
        typed,
        diagnostics.is_empty() && deferred.is_empty(),
    );
    if !formed_publication::finalize(
        typed,
        &diagnostics,
        ordinary_deferred,
        &mut formed_owned_locals,
    ) {
        nullable_whens.clear();
        borrow_return_origins.clear();
        loan_action_observations.clear();
        direct_call_loan_ends.clear();
        temporary_argument_unwinds = Default::default();
        borrow_call_handoffs.clear();
        borrow_call_prefix_ends.clear();
        borrow_forward_transports.clear();
        receiver_call_prefix_ends.clear();
        exclusive_call_prefix_ends.clear();
        receiver_call_return_ends.clear();
        string_clone_loan_ends.clear();
        borrow_call_transports.clear();
        conditional_range_seals.clear();
        paired_range_retirements.clear();
        return_borrow_retirements.clear();
        borrow_binding_transports.clear();
        borrow_results = Default::default();
        box_shared_arguments.clear();
        named_callable_prefixes.clear();
        computed_callee_retirements.clear();
        guarded_capture_inputs.clear();
        no_carry = Default::default();
        for plan in &mut iterations {
            plan.fresh_local_borrow = None;
        }
    }
    if !diagnostics.is_empty() || !type_facts_valid || !deferred.is_empty() {
        common_backing_choices.clear();
        replacement_choices.clear();
        previous_picks.clear();
        comma_when.clear();
        alternative_terminals.clear();
        thin_owned_deliveries.clear();
        pending_owned_aborts.clear();
        owned_conditional_aliases.clear();
        nested_callable_choices.clear();
        // Before the public Unit-wide fail-closed clear, the opt-in LP
        // observer can pair one independently completed ordinary CB receipt.
        // Exact global marker equality inside Capture excludes another failed source.
        if diagnostics.is_empty()
            && type_facts_valid
            && conditional_aliases.len() == 1
            && let Some(observer) = closure_inputs.mixed_loop
        {
            observer.record_independent_alias(typed, &deferred, || {
                super::UnitConditionalAliasCleanup::new(
                    conditional_aliases
                        .pop()
                        .expect("one completed ordinary alias"),
                )
            });
        }
        conditional_aliases.clear();
        retained_aliases.clear();
        map_choices.clear();
        callback_prefixes.clear();
    }
    drop_planner::retain_direct_only_relays(
        &mut thin_owned_deliveries,
        typed,
        names,
        &parsed_sources,
        &callable_provenance,
    );
    // Raw consumers share the public gate. Deferred keeps the legacy diagnostic
    // projection, but no sealed loop/B capability may survive global rejection.
    owner_observations = super::owner_transport::publish_observations(
        owner_observations,
        diagnostics.is_empty() && type_facts_valid,
        deferred.is_empty(),
    );
    nullable_whens.sort_by_key(|plan| plan.descriptor().expression());
    borrow_return_origins.sort_by_key(|fact| fact.expression());
    result::sort_borrow_results(&mut borrow_results);
    Ok(Analysis {
        indexed_copy_reads,
        when_observation,
        nullable_lexical_resource,
        prepared_partial_resources,
        prepared_loop_resources,
        conditional_break_pending,
        named_direct,
        rotation,
        same_backing_ranges,
        common_backing_choices,
        replacement_choices,
        previous_picks,
        finite_loop: finite,
        mixed_owned_breaks,
        mixed_owned_wrappers,
        comma_when,
        alternative_terminals,
        thin_owned_deliveries,
        pending_owned_aborts,
        owned_conditional_aliases,
        nested_callable_choices,
        conditional_aliases,
        retained_aliases,
        retained_map_choices: map_choices.retained,
        map_callback_choices: map_choices.inline,
        callback_prefixes,
        named_callable_prefixes,
        computed_callee_retirements,
        guarded_capture_inputs,
        no_carry,
        indexed_borrow_preparation,
        checked_indexed_local: (diagnostics.is_empty() && deferred.is_empty() && type_facts_valid)
            .then_some(checked_indexed_local)
            .flatten(),
        borrow_results,
        box_shared_arguments,
        nested_ranges,
        borrow_return_origins,
        callable_provenance,
        iteration_conditional_scopes,
        iteration_owner_scopes,
        iteration_loan_ends,
        iterations,
        map_iterations,
        map_iteration_templates,
        iteration_templates,
        iteration_required_exits,
        visited_lambdas,
        short_circuits: constant_control.then_some(short_circuits),
        constant_materializations,
        non_null_assertions,
        nullable_whens,
        ownership_primitives,
        field_replacements,
        diagnostics,
        formed_owned_locals,
        loans,
        owner_observations,
        loan_action_observations,
        direct_call_loan_ends,
        temporary_argument_unwinds,
        string_clone_loan_ends,
        borrow_call_handoffs,
        borrow_call_transports,
        conditional_range_seals,
        paired_range_retirements,
        return_borrow_retirements,
        borrow_binding_transports,
        borrow_forward_transports,
        borrow_call_prefix_ends,
        exclusive_call_prefix_ends,
        receiver_call_prefix_ends,
        receiver_call_return_ends,
        value_deliveries,
        receiver_facts,
        conditional_receiver_deliveries,
        rc_effects,
        construction_plans,
        drops,
        conditional_receiver_drops,
        deferred,
    })
}
#[allow(clippy::too_many_arguments)]
struct Checker<'a> {
    mixed_loop: Option<&'a crate::ownership_checking::mixed_loop_cleanup::Capture>,
    conditional_alias: conditional_alias::Observations,
    conditional_for_escape: Option<Box<escape_witness::ConditionalForExit>>,
    conditional_while_zero: Option<(crate::type_checking::UnitStatementId, UnitSymbolId)>,
    replacement_choice: replacement_choice::Observations,
    callback_prefix: callback_prefix::Observations,
    named_callable_prefix: Option<named_callable_prefix::Scope>,
    named_callable_prefixes: BTreeMap<UnitExpressionId, Option<named_callable_prefix::Witness>>,
    computed_callee_site: Option<computed_callee::Site>,
    computed_callee_retirements: BTreeMap<UnitExpressionId, Option<computed_callee::Retirement>>,
    guarded_capture_site: Option<guarded_capture_incoming::Site>,
    guarded_capture_inputs: BTreeMap<UnitExpressionId, Option<guarded_capture_incoming::Pair>>,
    nested_shared: Option<drop_planner::nested_shared::Request>,
    nullable_recurrence: std::cell::RefCell<Option<Box<drop_planner::nullable_recurrence::Watch>>>,
    active_indexed_copy_use: Option<ExpressionId>,
    indexed_caller_item: Option<crate::type_checking::UnitItemId>,
    indexed_copy_reads: BTreeMap<UnitExpressionId, UnitSymbolId>,
    element_field_reads: BTreeMap<UnitExpressionId, element_field_read::ElementFieldRead>,
    indexed_publication_obligations: Option<Vec<borrow_result::IndexedBorrowPublicationObligation>>,
    test_state: flow::CheckerTestState,
    same_backing_ranges: BTreeMap<crate::type_checking::UnitItemId, drop_planner::SameBackingScope>,
    paired_guard_receipts: BTreeMap<UnitExpressionId, UnitExpressionId>,
    active_same_backing_item: Option<crate::type_checking::UnitItemId>,
    borrow_call_admission: std::cell::OnceCell<borrow_call_admission::AdmissionIndex>,
    conditional_scope: Option<inline_range_custody::conditional_custody_tracker::Tracker>,
    mixed_single_backing_sites:
        BTreeMap<UnitExpressionId, Option<inline_range_custody::mixed_return::MixedRangeSite>>,
    mixed_range_tails: std::cell::OnceCell<BTreeMap<UnitExpressionId, [ExpressionId; 2]>>,
    mixed_range_returns:
        BTreeMap<UnitExpressionId, Option<inline_range_custody::mixed_return::MixedRangeSite>>,
    list_return_pairs: std::cell::RefCell<
        BTreeMap<UnitExpressionId, Option<borrow_call_use::return_argument_shape::pair::Pair>>,
    >,
    direct_return_borrow_callers: std::cell::OnceCell<BTreeMap<UnitExpressionId, ItemId>>,
    loop_spans: loop_spans::LoopSpans,
    loop_accesses: Vec<loop_carried_capture::LoopAccess>,
    // Exact source-local control and its terminal returns, for a single producer/consumer pair.
    return_borrow_candidates: BTreeMap<
        (UnitExpressionId, UnitExpressionId),
        (ExpressionId, ExpressionId, Option<ExpressionId>),
    >,
    list_forms: Option<&'a list_forms::ListForms>,
    callable_sources: &'a mut callable_provenance::Collection,
    iterations: BTreeMap<
        crate::type_checking::UnitStatementId,
        crate::ownership_checking::UnitIterationOwnershipPlan,
    >,
    map_iterations: BTreeMap<
        crate::type_checking::UnitStatementId,
        crate::ownership_checking::UnitMapIterationOwnershipPlan,
    >,
    entered_calls: std::collections::BTreeSet<UnitExpressionId>,
    interpolation_evaluations: super::super::callable_provenance::InterpolationEvaluations,
    call_dispatch: BTreeMap<UnitExpressionId, bool>,
    completed_arguments: std::collections::BTreeSet<UnitExpressionId>,
    visited_lambdas: std::collections::BTreeSet<UnitExpressionId>,
    constant_control: bool,
    exact_guard_scope: Option<neutral_guard::ExactGuardScope>,
    short_circuits: BTreeMap<UnitExpressionId, super::constant::UnitShortCircuitPlan>,
    constant_materializations:
        BTreeMap<UnitExpressionId, super::constant::UnitConstantMaterializationPlan>,
    sources: &'a SourceMap,
    parsed: &'a ParsedFile,
    parsed_sources: Option<&'a std::collections::HashMap<crate::source::SourceId, &'a ParsedFile>>,
    #[cfg(test)]
    cf_factory_constructions: Option<&'a ConstructionDescriptors>,
    source_unit: SourceUnitId,
    names: &'a CompilationUnitNames,
    typed: &'a CompilationUnitTypes,
    bindings: &'a BTreeMap<UnitSymbolId, UnitOwnershipBindingDescriptor>,
    capture_index: &'a closure::CaptureIndex<'a>,
    closures: &'a [UnitClosureDescriptor],
    transferabilities: &'a [Transferability],
    construction_descriptors: &'a BTreeMap<UnitExpressionId, UnitConstructionDescriptor>,
    references_by_span: BTreeMap<(usize, usize), UnitSymbolId>,
    symbols_by_span: BTreeMap<(usize, usize), UnitSymbolId>,
    variable_kinds: BTreeMap<UnitSymbolId, VariableKind>,
    field_kinds: &'a BTreeMap<UnitSymbolId, VariableKind>,
    contracts_by_call: BTreeMap<UnitExpressionId, Vec<UnitCallArgumentOwnershipContract>>,
    receiver_contracts_by_call: BTreeMap<UnitExpressionId, UnitCallReceiverOwnershipContract>,
    current_receiver: Option<ReceiverContext>,
    checking_borrow_return: bool,
    nested_borrow_returns: nested_borrow_return::Returns,
    nested_range: inline_range_custody::nested_range_binding::Selection,
    allowed_borrow_call: Option<ExpressionId>,
    inline_range: Option<inline_range_custody::Scope>,
    no_carry: Option<no_carry::Session>,
    no_carry_prefix: no_carry_prefix::Evidence,
    no_carry_proofs: Vec<crate::ownership_checking::loop_no_carry::Proof<UnitSymbolId>>,
    borrow_results: crate::ownership_checking::borrow_result::UnitBorrowResults,
    box_shared_arguments: BTreeMap<UnitExpressionId, Option<super::UnitBoxSharedArgumentFact>>,
    range_use_slots: BTreeMap<UnitExpressionId, usize>,
    range_producers: crate::ownership_checking::range_producer::UnitRangeProducers,
    normal_member_receivers: borrow_call_use::normal_member::Receivers,
    member_return_guards: BTreeMap<(UnitExpressionId, UnitExpressionId), UnitExpressionId>,
    range_join_arm: Option<traversal::RangeJoinArm>,
    alias_range_replacement: Option<traversal::alias_range_replacement::Site>,
    independent_range_arm: Option<traversal::IndependentRangeArm>,
    current_borrow_return: Option<borrow_result::BorrowReturnContext>,
    borrow_return_origins:
        Vec<crate::ownership_checking::BorrowReturnOriginFact<UnitExpressionId, UnitLoanTarget>>,
    expression_live_after: Vec<std::collections::BTreeSet<UnitSymbolId>>,
    branch_capture_releases: closure::BranchCaptureReleases,
    branch_release_holders: BTreeSet<UnitSymbolId>,
    call_capture_sources: closure::CallCaptureSources,
    if_branch_live_in: BTreeMap<usize, [std::collections::BTreeSet<UnitSymbolId>; 2]>,
    when_entry_live_in: BTreeMap<(usize, usize), std::collections::BTreeSet<UnitSymbolId>>,
    statement_live_after: Vec<std::collections::BTreeSet<UnitSymbolId>>,
    non_fallthrough_whiles: std::collections::BTreeSet<usize>,
    loop_has_exit: BTreeMap<usize, bool>,
    codes: Codes,
    diagnostics: &'a mut Vec<Diagnostic>,
    formed_owned_locals: Vec<UnitSymbolId>,
    // This Checker alone appends loans while analyzing one source.
    source_loan_base: usize,
    source_delivery_base: usize,
    source_construction_base: usize,
    lp_composite_constructions: std::cell::OnceCell<BTreeMap<UnitExpressionId, Option<usize>>>,
    unit_relay_roots: Option<&'a std::cell::OnceCell<thin_relay_index::RelayRoots>>,
    relay_roots: std::cell::OnceCell<thin_relay_index::RelayRoots>,
    relay_deliveries: std::cell::OnceCell<thin_relay_index::RelayDeliveries>,
    fresh_list_body: fresh_list_body::Session,
    loans: &'a mut Vec<UnitLoanFact>,
    value_deliveries: &'a mut Vec<UnitValueDeliveryFact>,
    // As with loans, only this source's receiver observations can be rolled back.
    source_receiver_base: usize,
    receiver_facts: &'a mut Vec<UnitReceiverOwnershipFact>,
    receiver_activations: Vec<UnitReceiverOwnershipFact>,
    conditional_receiver_deliveries: &'a mut Vec<UnitConditionalReceiverDeliveryFact>,
    rc_effects: &'a mut Vec<UnitRcOwnershipEffect>,
    construction_plans: &'a mut Vec<UnitConstructionOwnershipPlan>,
    non_null_assertions: &'a mut Vec<UnitNonNullAssertionOwnershipPlan>,
    ownership_primitives: Vec<crate::ownership_checking::UnitOwnershipPrimitiveOwnershipPlan>,
    field_replacements: Vec<crate::ownership_checking::UnitFieldReplaceOwnershipPlan>,
    checker_deferred: Vec<UnitOwnershipDeferredFact>,
    nullable_whens: nullable_when::Collection,
}
#[cfg(test)]
mod tests;
