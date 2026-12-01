//! Source-qualified body-local call ownership dataflow.
mod assignment;
mod borrow_binding;
mod borrow_call_admission;
mod borrow_call_use;
mod borrow_result;
mod call_contract;
mod callable_provenance;
pub(super) mod callback_prefix;
mod closure;
#[cfg(test)]
mod closure_lifecycle_probe;
mod construction;
mod loan_producers;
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
mod indexed_copy_field;
pub use drop_planner::alternative_terminal_lane::Plan as AlternativeOwnedTerminalPlan;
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
use receiver::ReceiverContext;
pub(super) mod conditional_break;
pub(super) mod finite_mode;
mod loop_control;
mod short_circuit;
#[cfg(feature = "d10-catalog-experiment")]
mod source_collection;
mod string;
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
    let mut construction_plans = Vec::new();
    let mut non_null_assertions = Vec::new();
    let mut nullable_whens = Vec::new();
    let mut ownership_primitives = Vec::new();
    let mut field_replacements = Vec::new();
    let mut borrow_return_origins = Vec::new();
    let mut no_carry = super::loop_no_carry::CompletedNoCarry::default();
    let mut nested_ranges = BTreeMap::new();
    let mut borrow_results = crate::ownership_checking::borrow_result::UnitBorrowResults::default();
    #[cfg(feature = "d10-catalog-experiment")]
    let mut catalogs = Vec::new();
    #[cfg(feature = "d10-catalog-experiment")]
    let mut loop_catalogs = Vec::new();
    #[cfg(feature = "d10-catalog-experiment")]
    let mut nested_catalogs = Vec::new();
    #[cfg(feature = "d10-catalog-experiment")]
    let mut dual_nested_catalogs = Vec::new();
    #[cfg(feature = "d10-catalog-experiment")]
    let mut after_child_catalogs = Vec::new();
    #[cfg(feature = "d10-catalog-experiment")]
    let mut wrapped_dual_catalogs = Vec::new();
    #[cfg(feature = "d10-catalog-experiment")]
    let mut split_source_catalogs = Vec::new();
    #[cfg(feature = "d10-catalog-experiment")]
    let mut wrapped_after_child_catalogs = Vec::new();
    let mut mixed_break_candidates = Vec::new();
    let (list_forms, mut mixed_wrapper_candidates) = (Default::default(), Vec::new());
    let mut comma_when = Vec::new();
    let mut alternative_terminals = Vec::new();
    let mut pending_owned_aborts = Vec::new();
    let mut common_backing_choices = Vec::new();
    let mut replacement_choices = Vec::new();
    let mut previous_picks = Vec::new();
    let mut owned_conditional_aliases = Vec::new();
    let mut nested_callable_choices = Vec::new();
    let mut conditional_aliases = Vec::new();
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
    let mut prepared_partial_resources = BTreeMap::new();
    let mut prepared_loop_resources = BTreeMap::new();
    #[cfg(feature = "d10-catalog-experiment")]
    let analysis_owner = std::sync::Arc::new(());
    #[cfg(feature = "d10-catalog-experiment")]
    let mut source_records = Vec::new();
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
    let mut parsed_sources = std::collections::HashMap::new();
    for input in inputs {
        parsed_sources
            .entry(input.source_id())
            .or_insert(input.parsed());
    }
    for source in names.index().source_units() {
        let parsed = parsed_sources.get(&source.source_id()).copied().ok_or(
            OwnershipCheckingError::InvalidUnitSource {
                source_unit: source.id().index(),
            },
        )?;
        #[cfg(feature = "d10-catalog-experiment")]
        let source_start = (
            loans.len(),
            receiver_facts.len(),
            construction_plans.len(),
            drops.len(),
            conditional_receiver_drops.len(),
        );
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
        #[cfg(feature = "d10-catalog-experiment")]
        {
            checker.analysis_owner = analysis_owner.clone();
        }
        checker.list_forms = Some(&list_forms);
        checker.parsed_sources = Some(&parsed_sources);
        checker.constant_control = constant_control;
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
        let mut drop_analysis = checker.run()?;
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
        #[cfg(feature = "d10-catalog-experiment")]
        let iteration_collection = source_collection::capture_iteration(&checker, &drop_analysis);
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
        #[cfg(feature = "d10-catalog-experiment")]
        catalogs.extend(drop_analysis.catalog);
        #[cfg(feature = "d10-catalog-experiment")]
        loop_catalogs.extend(drop_analysis.loop_catalog);
        #[cfg(feature = "d10-catalog-experiment")]
        nested_catalogs.extend(drop_analysis.nested_catalog);
        #[cfg(feature = "d10-catalog-experiment")]
        dual_nested_catalogs.extend(drop_analysis.dual_nested_catalog);
        #[cfg(feature = "d10-catalog-experiment")]
        after_child_catalogs.extend(drop_analysis.after_child_catalog);
        #[cfg(feature = "d10-catalog-experiment")]
        wrapped_dual_catalogs.extend(drop_analysis.wrapped_dual_catalog);
        #[cfg(feature = "d10-catalog-experiment")]
        split_source_catalogs.extend(drop_analysis.split_source_catalog);
        pending_owned_aborts.extend(drop_analysis.pending_owned_aborts);
        #[cfg(feature = "d10-catalog-experiment")]
        wrapped_after_child_catalogs.extend(drop_analysis.wrapped_after_child_catalog);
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
        callback_prefixes.extend(drop_analysis.callback_prefixes);
        named_callable_prefixes.extend(drop_analysis.named_callable_prefixes);
        computed_callee_retirements.extend(drop_analysis.computed_callee_retirements);
        guarded_capture_inputs.extend(drop_analysis.guarded_capture_inputs);
        conditional_receiver_drops.extend(drop_analysis.conditional_receiver_drops);
        deferred.extend(drop_analysis.deferred);
        prepared_partial_resources.extend(drop_analysis.prepared_partial_resources);
        prepared_loop_resources.extend(drop_analysis.prepared_loop_resources);
        deferred.extend(checker.checker_deferred);
        ownership_primitives.extend(checker.ownership_primitives);
        field_replacements.extend(checker.field_replacements);
        borrow_return_origins.extend(checker.borrow_return_origins);
        borrow_results.append_checked_source(checker.borrow_results);
        borrow_results.ends.extend(drop_analysis.no_carry.ends);
        if let Some((binding, receipt)) = drop_analysis.nested_range {
            nested_ranges.insert(binding, receipt);
        }
        borrow_results
            .lexical_alias_replacements
            .extend(drop_analysis.lexical_alias_replacements);
        #[cfg(feature = "d10-catalog-experiment")]
        let loan_producers = checker.loan_producers.finish();
        #[cfg(feature = "d10-catalog-experiment")]
        source_records.push(source_collection::capture_source(
            source.id(),
            source_start,
            (
                &loans,
                &receiver_facts,
                &construction_plans,
                &drops,
                &conditional_receiver_drops,
            ),
            drop_analysis.drop_traversals,
            iteration_collection,
            loan_producers,
        ));
    }
    let finite = finite.and_then(|row| row.publish(&mut diagnostics, deferred.is_empty()));
    let rotation = rotation.finish(typed, &mut diagnostics, &deferred);
    let named_direct = named_direct.finish(typed, &mut diagnostics, &deferred);
    let conditional_break_pending = conditional_break_pending.and_then(|pending| {
        pending.veto_or_keep(
            &mut diagnostics,
            deferred.is_empty() && typed.has_valid_type_facts(),
        )
    });
    if !diagnostics.is_empty() || !deferred.is_empty() || !typed.has_valid_type_facts() {
        same_backing_ranges.clear();
    }
    let diagnostics: Vec<Diagnostic> =
        ordered_unit_diagnostics(sources, names.index().source_units(), &diagnostics)?
            .into_iter()
            .cloned()
            .collect();
    if !deferred.is_empty() {
        conditional_receiver_deliveries.clear();
    }
    if !deferred.is_empty() || !diagnostics.is_empty() || !typed.has_valid_type_facts() {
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
    let callable_provenance = if diagnostics.is_empty() && typed.has_valid_type_facts() {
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
    if !formed_publication::finalize(typed, &diagnostics, &deferred, &mut formed_owned_locals) {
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
        named_callable_prefixes.clear();
        computed_callee_retirements.clear();
        guarded_capture_inputs.clear();
        no_carry = Default::default();
        for plan in &mut iterations {
            plan.fresh_local_borrow = None;
        }
    }
    if !diagnostics.is_empty() || !typed.has_valid_type_facts() || !deferred.is_empty() {
        common_backing_choices.clear();
        replacement_choices.clear();
        previous_picks.clear();
        comma_when.clear();
        alternative_terminals.clear();
        pending_owned_aborts.clear();
        owned_conditional_aliases.clear();
        nested_callable_choices.clear();
        conditional_aliases.clear();
        callback_prefixes.clear();
    }
    // Raw consumers share the public gate. Deferred keeps the legacy diagnostic
    // projection, but no sealed loop/B capability may survive global rejection.
    owner_observations = super::owner_transport::publish_observations(
        owner_observations,
        diagnostics.is_empty() && typed.has_valid_type_facts(),
        deferred.is_empty(),
    );
    nullable_whens.sort_by_key(|plan| plan.descriptor().expression());
    borrow_return_origins.sort_by_key(|fact| fact.expression());
    borrow_results.bindings.sort_by_key(|fact| fact.binding);
    borrow_results
        .range_uses
        .sort_by_key(|fact| fact.expression());
    Ok(Analysis {
        indexed_copy_reads,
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
        pending_owned_aborts,
        owned_conditional_aliases,
        nested_callable_choices,
        conditional_aliases,
        callback_prefixes,
        named_callable_prefixes,
        computed_callee_retirements,
        guarded_capture_inputs,
        #[cfg(feature = "d10-catalog-experiment")]
        source_collection_ledger: super::d10_catalog_experiment::SourceCollectionLedger::new(
            analysis_owner.clone(),
            source_records,
            call_inputs.arguments,
            call_inputs.receivers,
        ),
        #[cfg(feature = "d10-catalog-experiment")]
        split_source_catalogs,
        #[cfg(feature = "d10-catalog-experiment")]
        analysis_owner,
        #[cfg(feature = "d10-catalog-experiment")]
        catalogs,
        #[cfg(feature = "d10-catalog-experiment")]
        loop_catalogs,
        #[cfg(feature = "d10-catalog-experiment")]
        nested_catalogs,
        #[cfg(feature = "d10-catalog-experiment")]
        dual_nested_catalogs,
        #[cfg(feature = "d10-catalog-experiment")]
        after_child_catalogs,
        #[cfg(feature = "d10-catalog-experiment")]
        wrapped_dual_catalogs,
        #[cfg(feature = "d10-catalog-experiment")]
        wrapped_after_child_catalogs,
        no_carry,
        borrow_results,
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
    indexed_copy_reads: BTreeMap<UnitExpressionId, UnitSymbolId>,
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
    // Exact source-local control and its terminal returns, for a single producer/consumer pair.
    return_borrow_candidates: BTreeMap<
        (UnitExpressionId, UnitExpressionId),
        (ExpressionId, ExpressionId, Option<ExpressionId>),
    >,
    #[cfg(feature = "d10-catalog-experiment")]
    loan_producers: loan_producers::Collection,
    #[cfg(feature = "d10-catalog-experiment")]
    analysis_owner: std::sync::Arc<()>,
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
    range_use_slots: BTreeMap<UnitExpressionId, usize>,
    range_producers: crate::ownership_checking::range_producer::UnitRangeProducers,
    normal_member_receivers: borrow_call_use::normal_member::Receivers,
    member_return_guards: BTreeMap<(UnitExpressionId, UnitExpressionId), UnitExpressionId>,
    range_join_arm: Option<traversal::RangeJoinArm>,
    alias_range_replacement: Option<traversal::alias_range_replacement::Site>,
    independent_range_arm: Option<traversal::IndependentRangeArm>,
    current_borrow_return:
        Option<crate::ownership_checking::borrow_result::ReturnSource<UnitSymbolId>>,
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
impl<'a> Checker<'a> {
    /// Only Phase 2 selected uses are values; their namespace is never evaluated.
    #[allow(clippy::too_many_arguments)]
    fn new(
        sources: &'a SourceMap,
        parsed: &'a ParsedFile,
        source_unit: SourceUnitId,
        names: &'a CompilationUnitNames,
        typed: &'a CompilationUnitTypes,
        bindings: &'a BTreeMap<UnitSymbolId, UnitOwnershipBindingDescriptor>,
        field_kinds: &'a BTreeMap<UnitSymbolId, VariableKind>,
        contracts: &[UnitCallArgumentOwnershipContract],
        receiver_contracts: &[UnitCallReceiverOwnershipContract],
        capture_index: &'a closure::CaptureIndex<'a>,
        closures: &'a [UnitClosureDescriptor],
        transferabilities: &'a [Transferability],
        construction_descriptors: &'a BTreeMap<UnitExpressionId, UnitConstructionDescriptor>,
        codes: Codes,
        diagnostics: &'a mut Vec<Diagnostic>,
        loans: &'a mut Vec<UnitLoanFact>,
        value_deliveries: &'a mut Vec<UnitValueDeliveryFact>,
        receiver_facts: &'a mut Vec<UnitReceiverOwnershipFact>,
        conditional_receiver_deliveries: &'a mut Vec<UnitConditionalReceiverDeliveryFact>,
        rc_effects: &'a mut Vec<UnitRcOwnershipEffect>,
        construction_plans: &'a mut Vec<UnitConstructionOwnershipPlan>,
        non_null_assertions: &'a mut Vec<UnitNonNullAssertionOwnershipPlan>,
        callable_sources: &'a mut callable_provenance::Collection,
    ) -> Result<Self, OwnershipCheckingError> {
        sources.source_text(parsed.source_id())?;
        let resolution = names
            .source_units()
            .get(source_unit.index())
            .filter(|source| source.source_unit() == source_unit)
            .ok_or(OwnershipCheckingError::InvalidUnitSource {
                source_unit: source_unit.index(),
            })?
            .resolution();
        let mut symbols_by_span = BTreeMap::new();
        for symbol in resolution.symbols().iter() {
            symbols_by_span.insert(
                span_key(symbol.span()),
                UnitSymbolId::new(source_unit, symbol.id()),
            );
        }
        let mut references_by_span = BTreeMap::new();
        for reference in names
            .references()
            .iter()
            .filter(|reference| reference.source_unit() == source_unit)
        {
            let symbol = match reference.target() {
                UnitReferenceTarget::Symbol(symbol) => Some(*symbol),
                UnitReferenceTarget::Declaration(declaration) => {
                    names.declaration_symbol(*declaration)
                }
                _ => None,
            };
            if let Some(symbol) = symbol {
                references_by_span.insert(span_key(reference.span()), symbol);
            }
        }
        let mut contracts_by_call = BTreeMap::<_, Vec<_>>::new();
        for contract in contracts
            .iter()
            .copied()
            .filter(|contract| contract.call().source_unit() == source_unit)
        {
            contracts_by_call
                .entry(contract.call())
                .or_default()
                .push(contract);
        }
        let mut receiver_contracts_by_call = BTreeMap::new();
        for contract in receiver_contracts
            .iter()
            .copied()
            .filter(|contract| contract.call().source_unit() == source_unit)
        {
            if receiver_contracts_by_call
                .insert(contract.call(), contract)
                .is_some()
            {
                return Err(OwnershipCheckingError::InvalidUnitCall {
                    source_unit: contract.call().source_unit().index(),
                    expression: contract.call().expression().index(),
                });
            }
        }
        let source_loan_base = loans.len();
        let source_delivery_base = value_deliveries.len();
        let source_receiver_base = receiver_facts.len();
        Ok(Self {
            source_loan_base,
            source_delivery_base,
            fresh_list_body: Default::default(),
            source_receiver_base,
            #[cfg(feature = "d10-catalog-experiment")]
            loan_producers: loan_producers::Collection::new(source_loan_base),
            list_forms: None,
            callable_sources,
            iterations: BTreeMap::new(),
            map_iterations: BTreeMap::new(),
            entered_calls: std::collections::BTreeSet::new(),
            interpolation_evaluations: BTreeMap::new(),
            call_dispatch: BTreeMap::new(),
            completed_arguments: std::collections::BTreeSet::new(),
            visited_lambdas: std::collections::BTreeSet::new(),
            #[cfg(feature = "d10-catalog-experiment")]
            analysis_owner: std::sync::Arc::new(()),
            constant_control: false,
            exact_guard_scope: None,
            short_circuits: BTreeMap::new(),
            constant_materializations: BTreeMap::new(),
            sources,
            parsed,
            parsed_sources: None,
            source_unit,
            names,
            typed,
            bindings,
            capture_index,
            closures,
            transferabilities,
            construction_descriptors,
            references_by_span,
            symbols_by_span,
            variable_kinds: BTreeMap::new(),
            field_kinds,
            contracts_by_call,
            receiver_contracts_by_call,
            current_receiver: None,
            checking_borrow_return: false,
            nested_borrow_returns: Default::default(),
            nested_range: Default::default(),
            allowed_borrow_call: None,
            inline_range: None,
            no_carry: None,
            no_carry_prefix: Default::default(),
            no_carry_proofs: Vec::new(),
            borrow_results: Default::default(),
            nested_shared: None,
            nullable_recurrence: Default::default(),
            active_indexed_copy_use: None,
            indexed_copy_reads: BTreeMap::new(),
            test_state: Default::default(),
            same_backing_ranges: BTreeMap::new(),
            paired_guard_receipts: BTreeMap::new(),
            active_same_backing_item: None,
            range_use_slots: BTreeMap::new(),
            conditional_alias: Default::default(),
            replacement_choice: Default::default(),
            conditional_for_escape: None,
            conditional_while_zero: None,
            callback_prefix: Default::default(),
            named_callable_prefix: None,
            named_callable_prefixes: BTreeMap::new(),
            computed_callee_site: None,
            computed_callee_retirements: BTreeMap::new(),
            guarded_capture_site: None,
            guarded_capture_inputs: BTreeMap::new(),
            borrow_call_admission: std::cell::OnceCell::new(),
            conditional_scope: None,
            mixed_single_backing_sites: BTreeMap::new(),
            mixed_range_tails: std::cell::OnceCell::new(),
            mixed_range_returns: BTreeMap::new(),
            list_return_pairs: std::cell::RefCell::default(),
            direct_return_borrow_callers: std::cell::OnceCell::new(),
            return_borrow_candidates: BTreeMap::new(),
            loop_spans: loop_spans::LoopSpans::default(),
            range_producers: Default::default(),
            normal_member_receivers: Default::default(),
            member_return_guards: Default::default(),
            range_join_arm: None,
            alias_range_replacement: None,
            independent_range_arm: None,
            current_borrow_return: None,
            borrow_return_origins: Vec::new(),
            expression_live_after: Vec::new(),
            branch_capture_releases: BTreeMap::new(),
            branch_release_holders: BTreeSet::new(),
            call_capture_sources: BTreeMap::new(),
            if_branch_live_in: BTreeMap::new(),
            when_entry_live_in: BTreeMap::new(),
            statement_live_after: Vec::new(),
            non_fallthrough_whiles: Default::default(),
            loop_has_exit: BTreeMap::new(),
            codes,
            diagnostics,
            formed_owned_locals: Vec::new(),
            loans,
            value_deliveries,
            receiver_facts,
            receiver_activations: Vec::new(),
            conditional_receiver_deliveries,
            rc_effects,
            construction_plans,
            non_null_assertions,
            ownership_primitives: Vec::new(),
            field_replacements: Vec::new(),
            checker_deferred: Vec::new(),
            nullable_whens: Default::default(),
        })
    }
}
#[cfg(test)]
mod tests;
