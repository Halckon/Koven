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
mod construction;
mod loan_producers;
mod loop_spans;
pub(super) mod replacement_choice;
use construction::collect_construction_descriptors;
mod computed_callee;
pub(super) mod conditional_alias;
mod container;
mod control;
pub(super) mod drop_planner;
pub use drop_planner::alternative_terminal_lane::Plan as AlternativeOwnedTerminalPlan;
mod elvis;
mod escape_witness;
mod flow;
mod formed_publication;
use formed_publication::span_key;
#[cfg(test)]
mod formed_tests;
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
mod scope_escape;
use receiver::ReceiverContext;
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
use std::collections::BTreeMap;
pub(super) struct Analysis {
    pub(super) finite_loop: Option<crate::ownership_checking::UnitSelectedOwnedLoop>,
    pub(super) mixed_owned_breaks: BTreeMap<
        crate::type_checking::UnitStatementId,
        crate::ownership_checking::UnitMixedOwnedBreak,
    >,
    pub(super) mixed_owned_wrappers: drop_planner::mixed_owned_wrapper::Receipts,
    pub(super) comma_when: Vec<crate::ownership_checking::UnitCommaWhenCleanup>,
    pub(super) alternative_terminals: Vec<Box<[AlternativeOwnedTerminalPlan; 2]>>,
    pub(super) common_backing_choices:
        Vec<drop_planner::replacement_choice::common_backing::Receipt>,
    pub(super) replacement_choices: Vec<drop_planner::replacement_choice::Receipt>,
    pub(super) previous_picks: Vec<drop_planner::conditional_alias_cleanup::PreviousPickReceipt>,
    pub(super) owned_conditional_aliases:
        Vec<drop_planner::conditional_alias_cleanup::OwnedReceipt>,
    pub(super) nested_callable_choices: Vec<drop_planner::conditional_alias_cleanup::NestedReceipt>,
    pub(super) conditional_aliases: Vec<drop_planner::conditional_alias_cleanup::Receipt>,
    pub(super) callback_prefixes: Vec<drop_planner::callback_prefix_cleanup::Receipt>,
    pub(super) named_callable_prefixes: Vec<drop_planner::named_callable_cleanup::Receipt>,
    pub(super) computed_callee_retirements: Vec<drop_planner::computed_callee_cleanup::Receipt>,
    pub(super) guarded_capture_inputs: Vec<drop_planner::guarded_teardown::Receipt>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(super) source_collection_ledger: super::d10_catalog_experiment::SourceCollectionLedger,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(super) split_source_catalogs: Vec<super::d10_catalog_experiment::SplitSourcePending>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(super) analysis_owner: std::sync::Arc<()>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(super) catalogs: Vec<super::d10_catalog_experiment::Pending>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(super) loop_catalogs: Vec<super::d10_catalog_experiment::LoopPending>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(super) nested_catalogs: Vec<super::d10_catalog_experiment::NestedPending>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(super) dual_nested_catalogs: Vec<super::d10_catalog_experiment::DualNestedPending>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(super) after_child_catalogs: Vec<super::d10_catalog_experiment::AfterChildPending>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(super) wrapped_dual_catalogs: Vec<super::d10_catalog_experiment::WrappedDualPending>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(super) wrapped_after_child_catalogs:
        Vec<super::d10_catalog_experiment::WrappedAfterChildPending>,
    pub(super) no_carry: super::loop_no_carry::CompletedNoCarry,
    pub(super) borrow_return_origins:
        Vec<crate::ownership_checking::BorrowReturnOriginFact<UnitExpressionId, UnitLoanTarget>>,
    pub(super) callable_provenance:
        crate::ownership_checking::callable_provenance::UnitCallableFacts,
    pub(super) iteration_conditional_scopes: Vec<(
        super::UnitConditionalReceiverDropFact,
        Vec<crate::type_checking::UnitStatementId>,
    )>,
    pub(super) iteration_owner_scopes: Vec<(
        crate::type_checking::UnitStatementId,
        crate::ownership_checking::UnitDropTarget,
        bool,
    )>,
    pub(super) iteration_loan_ends: Vec<(
        crate::ownership_checking::UnitDropPoint,
        crate::ownership_checking::UnitIterationCleanupAction,
    )>,
    pub(super) iterations: Vec<crate::ownership_checking::UnitIterationOwnershipPlan>,
    pub(super) map_iterations: Vec<crate::ownership_checking::UnitMapIterationOwnershipPlan>,
    pub(super) map_iteration_templates:
        Vec<crate::ownership_checking::UnitMapIterationOwnershipPlan>,
    pub(super) iteration_templates: Vec<crate::ownership_checking::UnitIterationOwnershipPlan>,
    pub(super) iteration_required_exits: Vec<(
        crate::type_checking::UnitStatementId,
        crate::ownership_checking::UnitIterationExitKind,
        crate::ownership_checking::UnitDropPoint,
    )>,
    pub(super) visited_lambdas: std::collections::BTreeSet<UnitExpressionId>,
    pub(super) short_circuits: Option<Vec<super::constant::UnitShortCircuitPlan>>,
    pub(super) constant_materializations: Vec<super::constant::UnitConstantMaterializationPlan>,
    pub(super) diagnostics: Vec<Diagnostic>,
    pub(super) formed_owned_locals: Vec<UnitSymbolId>,
    pub(super) owner_observations: Vec<super::UnitOwnerObservation>,
    pub(super) receiver_call_prefix_ends: Vec<super::UnitReceiverCallPrefixEndFact>,
    pub(super) receiver_call_return_ends: Vec<super::UnitReceiverCallReturnEndFact>,
    pub(super) exclusive_call_prefix_ends: Vec<super::UnitExclusiveCallPrefixEndFact>,
    pub(super) borrow_call_prefix_ends: Vec<super::UnitBorrowCallPrefixEndFact>,
    pub(super) borrow_call_handoffs: Vec<super::UnitBorrowCallHandoffFact>,
    pub(super) borrow_call_transports: Vec<super::UnitBorrowCallTransportFact>,
    pub(super) conditional_range_seals: Vec<ConditionalRangeCustody>,
    pub(super) paired_range_retirements: Vec<super::PairedRangeRetirement>,
    pub(super) return_borrow_retirements: Vec<super::loan::ReturnBorrowRetirement>,
    pub(super) borrow_binding_transports: Vec<super::UnitBorrowBindingTransportFact>,
    pub(super) borrow_forward_transports: Vec<super::UnitBorrowForwardTransportFact>,
    pub(super) loan_action_observations: Vec<super::UnitLoanActionObservation>,
    pub(super) direct_call_loan_ends: Vec<super::UnitDirectCallLoanEndFact>,
    pub(super) class_result_argument_unwinds: Vec<super::UnitDirectCallLoanEndFact>,
    pub(super) string_clone_loan_ends: Vec<crate::ownership_checking::UnitStringCloneLoanEndFact>,
    pub(super) loans: Vec<UnitLoanFact>,
    pub(super) borrow_results: crate::ownership_checking::borrow_result::UnitBorrowResults,
    pub(super) value_deliveries: Vec<UnitValueDeliveryFact>,
    pub(super) receiver_facts: Vec<UnitReceiverOwnershipFact>,
    pub(super) conditional_receiver_deliveries: Vec<UnitConditionalReceiverDeliveryFact>,
    pub(super) rc_effects: Vec<UnitRcOwnershipEffect>,
    pub(super) construction_plans: Vec<UnitConstructionOwnershipPlan>,
    pub(super) non_null_assertions: Vec<UnitNonNullAssertionOwnershipPlan>,
    pub(super) nullable_whens: Vec<super::UnitNullableWhenOwnershipPlan>,
    pub(super) field_replacements: Vec<crate::ownership_checking::UnitFieldReplaceOwnershipPlan>,
    pub(super) ownership_primitives:
        Vec<crate::ownership_checking::UnitOwnershipPrimitiveOwnershipPlan>,
    pub(super) drops: Vec<UnitDropFact>,
    pub(super) conditional_receiver_drops: Vec<UnitConditionalReceiverDropFact>,
    pub(super) deferred: Vec<UnitOwnershipDeferredFact>,
}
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
    let construction_descriptors = collect_construction_descriptors(
        typed.constructions(),
        names.index().source_units().len(),
    )?;
    for source in names.index().source_units() {
        let input = inputs
            .iter()
            .copied()
            .find(|input| input.source_id() == source.source_id())
            .ok_or(OwnershipCheckingError::InvalidUnitSource {
                source_unit: source.id().index(),
            })?;
        if let Some(descriptors) = construction_descriptors.get(&source.id()) {
            construction::validate_constructions(
                input.parsed(),
                source.id(),
                typed,
                descriptors.values(),
            )?;
        }
    }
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
    let mut class_result_argument_unwinds = Vec::new();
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
    #[cfg(feature = "d10-catalog-experiment")]
    let analysis_owner = std::sync::Arc::new(());
    #[cfg(feature = "d10-catalog-experiment")]
    let mut source_records = Vec::new();
    let capture_index = closure::capture_index(closure_inputs.captures, typed);
    let finite_enabled = !constant_control && !capture_index.is_empty();
    let finite_candidate = finite_mode::select_if_needed(inputs, names, finite_enabled);
    let empty_construction_descriptors = BTreeMap::new();
    let field_kinds = traversal::collect_field_mutability(inputs, names)?;
    let range_producers =
        crate::ownership_checking::range_producer::collect_unit(sources, inputs, names, typed)?;
    for source in names.index().source_units() {
        let input = inputs
            .iter()
            .copied()
            .find(|input| input.source_id() == source.source_id())
            .ok_or(OwnershipCheckingError::InvalidUnitSource {
                source_unit: source.id().index(),
            })?;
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
            input.parsed(),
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
        checker.constant_control = constant_control;
        checker.range_producers = range_producers.clone();
        let (drop_analysis, selected) = finite_mode::run(
            &mut checker,
            finite_candidate,
            #[cfg(test)]
            finite_policy,
        )?;
        finite = selected.or(finite);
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
        let iteration_collection = source_collection::capture_iteration(&checker, &drop_analysis);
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
        class_result_argument_unwinds.extend(drop_analysis.class_result_argument_unwinds);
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
        drops.extend(drop_analysis.drops);
        nested_callable_choices.extend(drop_analysis.nested_callable_choices);
        conditional_aliases.extend(drop_analysis.conditional_aliases);
        callback_prefixes.extend(drop_analysis.callback_prefixes);
        named_callable_prefixes.extend(drop_analysis.named_callable_prefixes);
        computed_callee_retirements.extend(drop_analysis.computed_callee_retirements);
        guarded_capture_inputs.extend(drop_analysis.guarded_capture_inputs);
        conditional_receiver_drops.extend(drop_analysis.conditional_receiver_drops);
        deferred.extend(drop_analysis.deferred);
        deferred.extend(checker.checker_deferred);
        ownership_primitives.extend(checker.ownership_primitives);
        field_replacements.extend(checker.field_replacements);
        borrow_return_origins.extend(checker.borrow_return_origins);
        borrow_results
            .range_returns
            .extend(checker.borrow_results.range_returns);
        borrow_results
            .range_uses
            .extend(checker.borrow_results.range_uses);
        borrow_results
            .call_uses
            .extend(checker.borrow_results.call_uses);
        borrow_results
            .bindings
            .extend(checker.borrow_results.bindings);
        borrow_results
            .forwarded
            .extend(checker.borrow_results.forwarded);
        borrow_results.ends.extend(drop_analysis.no_carry.ends);
        borrow_results
            .closed_range_joins
            .extend(checker.borrow_results.closed_range_joins);
        borrow_results
            .closed_range_pairs
            .extend(checker.borrow_results.closed_range_pairs);
        borrow_results
            .named_range_loop_reuses
            .extend(checker.borrow_results.named_range_loop_reuses);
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
    let diagnostics: Vec<Diagnostic> =
        ordered_unit_diagnostics(sources, names.index().source_units(), &diagnostics)?
            .into_iter()
            .cloned()
            .collect();
    if !deferred.is_empty() {
        conditional_receiver_deliveries.clear();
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
        class_result_argument_unwinds.clear();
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
    }
    if !diagnostics.is_empty() || !typed.has_valid_type_facts() || !deferred.is_empty() {
        common_backing_choices.clear();
        replacement_choices.clear();
        previous_picks.clear();
        comma_when.clear();
        alternative_terminals.clear();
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
        common_backing_choices,
        replacement_choices,
        previous_picks,
        finite_loop: finite,
        mixed_owned_breaks,
        mixed_owned_wrappers,
        comma_when,
        alternative_terminals,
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
        class_result_argument_unwinds,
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
    replacement_choice: replacement_choice::Observations,
    callback_prefix: callback_prefix::Observations,
    named_callable_prefix: Option<named_callable_prefix::Scope>,
    named_callable_prefixes: BTreeMap<UnitExpressionId, Option<named_callable_prefix::Witness>>,
    computed_callee_site: Option<computed_callee::Site>,
    computed_callee_retirements: BTreeMap<UnitExpressionId, Option<computed_callee::Retirement>>,
    guarded_capture_site: Option<guarded_capture_incoming::Site>,
    guarded_capture_inputs: BTreeMap<UnitExpressionId, Option<guarded_capture_incoming::Pair>>,
    test_state: flow::CheckerTestState,
    borrow_call_admission: std::cell::OnceCell<borrow_call_admission::AdmissionIndex>,
    conditional_scope: Option<inline_range_custody::conditional_custody_tracker::Tracker>,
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
    short_circuits: BTreeMap<UnitExpressionId, super::constant::UnitShortCircuitPlan>,
    constant_materializations:
        BTreeMap<UnitExpressionId, super::constant::UnitConstantMaterializationPlan>,
    sources: &'a SourceMap,
    parsed: &'a ParsedFile,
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
    allowed_borrow_call: Option<ExpressionId>,
    inline_range: Option<inline_range_custody::Scope>,
    no_carry: Option<no_carry::Session>,
    no_carry_prefix: no_carry_prefix::Evidence,
    no_carry_proofs: Vec<crate::ownership_checking::loop_no_carry::Proof<UnitSymbolId>>,
    borrow_results: crate::ownership_checking::borrow_result::UnitBorrowResults,
    range_use_slots: BTreeMap<UnitExpressionId, usize>,
    range_producers: crate::ownership_checking::range_producer::UnitRangeProducers,
    normal_member_receivers: borrow_call_use::normal_member::Receivers,
    range_join_arm: Option<traversal::RangeJoinArm>,
    current_borrow_return:
        Option<crate::ownership_checking::borrow_result::ReturnSource<UnitSymbolId>>,
    borrow_return_origins:
        Vec<crate::ownership_checking::BorrowReturnOriginFact<UnitExpressionId, UnitLoanTarget>>,
    expression_live_after: Vec<std::collections::BTreeSet<UnitSymbolId>>,
    branch_capture_releases: closure::BranchCaptureReleases,
    call_capture_sources: closure::CallCaptureSources,
    if_branch_live_in: BTreeMap<usize, [std::collections::BTreeSet<UnitSymbolId>; 2]>,
    when_entry_live_in: BTreeMap<(usize, usize), std::collections::BTreeSet<UnitSymbolId>>,
    statement_live_after: Vec<std::collections::BTreeSet<UnitSymbolId>>,
    non_fallthrough_whiles: std::collections::BTreeSet<usize>,
    loop_has_exit: BTreeMap<usize, bool>,
    codes: Codes,
    diagnostics: &'a mut Vec<Diagnostic>,
    formed_owned_locals: Vec<UnitSymbolId>,
    loans: &'a mut Vec<UnitLoanFact>,
    value_deliveries: &'a mut Vec<UnitValueDeliveryFact>,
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
        Ok(Self {
            #[cfg(feature = "d10-catalog-experiment")]
            loan_producers: loan_producers::Collection::new(loans.len()),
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
            short_circuits: BTreeMap::new(),
            constant_materializations: BTreeMap::new(),
            sources,
            parsed,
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
            allowed_borrow_call: None,
            inline_range: None,
            no_carry: None,
            no_carry_prefix: Default::default(),
            no_carry_proofs: Vec::new(),
            borrow_results: Default::default(),
            test_state: Default::default(),
            range_use_slots: BTreeMap::new(),
            conditional_alias: Default::default(),
            replacement_choice: Default::default(),
            callback_prefix: Default::default(),
            named_callable_prefix: None,
            named_callable_prefixes: BTreeMap::new(),
            computed_callee_site: None,
            computed_callee_retirements: BTreeMap::new(),
            guarded_capture_site: None,
            guarded_capture_inputs: BTreeMap::new(),
            borrow_call_admission: std::cell::OnceCell::new(),
            conditional_scope: None,
            mixed_range_tails: std::cell::OnceCell::new(),
            mixed_range_returns: BTreeMap::new(),
            list_return_pairs: std::cell::RefCell::default(),
            direct_return_borrow_callers: std::cell::OnceCell::new(),
            return_borrow_candidates: BTreeMap::new(),
            loop_spans: loop_spans::LoopSpans::default(),
            range_producers: Default::default(),
            normal_member_receivers: Default::default(),
            range_join_arm: None,
            current_borrow_return: None,
            borrow_return_origins: Vec::new(),
            expression_live_after: Vec::new(),
            branch_capture_releases: BTreeMap::new(),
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
