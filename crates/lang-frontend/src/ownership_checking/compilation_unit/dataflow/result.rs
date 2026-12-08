//! Qualified facts from the completed checked dataflow pass.
use super::*;

pub(in crate::ownership_checking::compilation_unit) struct Analysis {
    pub(in crate::ownership_checking::compilation_unit) prepared_loop_resources:
        BTreeMap<UnitExpressionId, super::super::PreparedLoopResource>,
    pub(in crate::ownership_checking::compilation_unit) prepared_partial_resources:
        BTreeMap<UnitExpressionId, super::super::PreparedPartialResource>,
    pub(in crate::ownership_checking::compilation_unit) indexed_copy_reads:
        BTreeMap<UnitExpressionId, UnitSymbolId>,
    pub(in crate::ownership_checking::compilation_unit) pending_owned_aborts:
        Vec<super::drop_planner::pending_owned_abort::UnitPendingOwnedCallable>,
    pub(in crate::ownership_checking::compilation_unit) conditional_break_pending:
        Option<Box<super::conditional_break::Pending>>,
    pub(in crate::ownership_checking::compilation_unit) named_direct:
        Option<Box<super::drop_planner::direct_replacement::Receipt>>,
    pub(in crate::ownership_checking::compilation_unit) rotation: Option<rotation_candidate::Ready>,
    pub(in crate::ownership_checking::compilation_unit) same_backing_ranges:
        Vec<super::super::SameBackingRangeRetirement>,
    pub(in crate::ownership_checking::compilation_unit) finite_loop:
        Option<crate::ownership_checking::UnitSelectedOwnedLoop>,
    pub(in crate::ownership_checking::compilation_unit) mixed_owned_breaks: BTreeMap<
        crate::type_checking::UnitStatementId,
        crate::ownership_checking::UnitMixedOwnedBreak,
    >,
    pub(in crate::ownership_checking::compilation_unit) mixed_owned_wrappers:
        super::drop_planner::mixed_owned_wrapper::Receipts,
    pub(in crate::ownership_checking::compilation_unit) comma_when:
        Vec<crate::ownership_checking::UnitCommaWhenCleanup>,
    pub(in crate::ownership_checking::compilation_unit) alternative_terminals:
        Vec<drop_planner::alternative_terminal_lane::TerminalPlanPair>,
    pub(in crate::ownership_checking::compilation_unit) common_backing_choices:
        Vec<super::drop_planner::replacement_choice::common_backing::Receipt>,
    pub(in crate::ownership_checking::compilation_unit) replacement_choices:
        Vec<super::drop_planner::replacement_choice::Receipt>,
    pub(in crate::ownership_checking::compilation_unit) previous_picks:
        Vec<super::drop_planner::conditional_alias_cleanup::PreviousPickReceipt>,
    pub(in crate::ownership_checking::compilation_unit) owned_conditional_aliases:
        Vec<super::drop_planner::conditional_alias_cleanup::OwnedReceipt>,
    pub(in crate::ownership_checking::compilation_unit) nested_callable_choices:
        Vec<super::drop_planner::conditional_alias_cleanup::NestedReceipt>,
    pub(in crate::ownership_checking::compilation_unit) conditional_aliases:
        Vec<super::drop_planner::conditional_alias_cleanup::Receipt>,
    pub(in crate::ownership_checking::compilation_unit) callback_prefixes:
        Vec<super::drop_planner::callback_prefix_cleanup::Receipt>,
    pub(in crate::ownership_checking::compilation_unit) named_callable_prefixes:
        Vec<super::drop_planner::named_callable_cleanup::Receipt>,
    pub(in crate::ownership_checking::compilation_unit) computed_callee_retirements:
        Vec<super::drop_planner::computed_callee_cleanup::Receipt>,
    pub(in crate::ownership_checking::compilation_unit) guarded_capture_inputs:
        Vec<super::drop_planner::guarded_teardown::Receipt>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(in crate::ownership_checking::compilation_unit) source_collection_ledger:
        super::super::d10_catalog_experiment::SourceCollectionLedger,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(in crate::ownership_checking::compilation_unit) split_source_catalogs:
        Vec<super::super::d10_catalog_experiment::SplitSourcePending>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(in crate::ownership_checking::compilation_unit) analysis_owner: std::sync::Arc<()>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(in crate::ownership_checking::compilation_unit) catalogs:
        Vec<super::super::d10_catalog_experiment::Pending>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(in crate::ownership_checking::compilation_unit) loop_catalogs:
        Vec<super::super::d10_catalog_experiment::LoopPending>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(in crate::ownership_checking::compilation_unit) nested_catalogs:
        Vec<super::super::d10_catalog_experiment::NestedPending>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(in crate::ownership_checking::compilation_unit) dual_nested_catalogs:
        Vec<super::super::d10_catalog_experiment::DualNestedPending>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(in crate::ownership_checking::compilation_unit) after_child_catalogs:
        Vec<super::super::d10_catalog_experiment::AfterChildPending>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(in crate::ownership_checking::compilation_unit) wrapped_dual_catalogs:
        Vec<super::super::d10_catalog_experiment::WrappedDualPending>,
    #[cfg(feature = "d10-catalog-experiment")]
    pub(in crate::ownership_checking::compilation_unit) wrapped_after_child_catalogs:
        Vec<super::super::d10_catalog_experiment::WrappedAfterChildPending>,
    pub(in crate::ownership_checking::compilation_unit) no_carry:
        super::super::loop_no_carry::CompletedNoCarry,
    pub(in crate::ownership_checking::compilation_unit) borrow_return_origins:
        Vec<crate::ownership_checking::BorrowReturnOriginFact<UnitExpressionId, UnitLoanTarget>>,
    pub(in crate::ownership_checking::compilation_unit) callable_provenance:
        crate::ownership_checking::callable_provenance::UnitCallableFacts,
    pub(in crate::ownership_checking::compilation_unit) iteration_conditional_scopes: Vec<(
        super::super::UnitConditionalReceiverDropFact,
        Vec<crate::type_checking::UnitStatementId>,
    )>,
    pub(in crate::ownership_checking::compilation_unit) iteration_owner_scopes: Vec<(
        crate::type_checking::UnitStatementId,
        crate::ownership_checking::UnitDropTarget,
        bool,
    )>,
    pub(in crate::ownership_checking::compilation_unit) iteration_loan_ends: Vec<(
        crate::ownership_checking::UnitDropPoint,
        crate::ownership_checking::UnitIterationCleanupAction,
    )>,
    pub(in crate::ownership_checking::compilation_unit) iterations:
        Vec<crate::ownership_checking::UnitIterationOwnershipPlan>,
    pub(in crate::ownership_checking::compilation_unit) map_iterations:
        Vec<crate::ownership_checking::UnitMapIterationOwnershipPlan>,
    pub(in crate::ownership_checking::compilation_unit) map_iteration_templates:
        Vec<crate::ownership_checking::UnitMapIterationOwnershipPlan>,
    pub(in crate::ownership_checking::compilation_unit) iteration_templates:
        Vec<crate::ownership_checking::UnitIterationOwnershipPlan>,
    pub(in crate::ownership_checking::compilation_unit) iteration_required_exits: Vec<(
        crate::type_checking::UnitStatementId,
        crate::ownership_checking::UnitIterationExitKind,
        crate::ownership_checking::UnitDropPoint,
    )>,
    pub(in crate::ownership_checking::compilation_unit) visited_lambdas:
        std::collections::BTreeSet<UnitExpressionId>,
    pub(in crate::ownership_checking::compilation_unit) short_circuits:
        Option<Vec<super::super::constant::UnitShortCircuitPlan>>,
    pub(in crate::ownership_checking::compilation_unit) constant_materializations:
        Vec<super::super::constant::UnitConstantMaterializationPlan>,
    pub(in crate::ownership_checking::compilation_unit) diagnostics: Vec<Diagnostic>,
    pub(in crate::ownership_checking::compilation_unit) formed_owned_locals: Vec<UnitSymbolId>,
    pub(in crate::ownership_checking::compilation_unit) owner_observations:
        Vec<super::super::UnitOwnerObservation>,
    pub(in crate::ownership_checking::compilation_unit) receiver_call_prefix_ends:
        Vec<super::super::UnitReceiverCallPrefixEndFact>,
    pub(in crate::ownership_checking::compilation_unit) receiver_call_return_ends:
        Vec<super::super::UnitReceiverCallReturnEndFact>,
    pub(in crate::ownership_checking::compilation_unit) exclusive_call_prefix_ends:
        Vec<super::super::UnitExclusiveCallPrefixEndFact>,
    pub(in crate::ownership_checking::compilation_unit) borrow_call_prefix_ends:
        Vec<super::super::UnitBorrowCallPrefixEndFact>,
    pub(in crate::ownership_checking::compilation_unit) borrow_call_handoffs:
        Vec<super::super::UnitBorrowCallHandoffFact>,
    pub(in crate::ownership_checking::compilation_unit) borrow_call_transports:
        Vec<super::super::UnitBorrowCallTransportFact>,
    pub(in crate::ownership_checking::compilation_unit) conditional_range_seals:
        Vec<ConditionalRangeCustody>,
    pub(in crate::ownership_checking::compilation_unit) paired_range_retirements:
        Vec<super::super::PairedRangeRetirement>,
    pub(in crate::ownership_checking::compilation_unit) return_borrow_retirements:
        Vec<super::super::loan::ReturnBorrowRetirement>,
    pub(in crate::ownership_checking::compilation_unit) borrow_binding_transports:
        Vec<super::super::UnitBorrowBindingTransportFact>,
    pub(in crate::ownership_checking::compilation_unit) borrow_forward_transports:
        Vec<super::super::UnitBorrowForwardTransportFact>,
    pub(in crate::ownership_checking::compilation_unit) loan_action_observations:
        Vec<super::super::UnitLoanActionObservation>,
    pub(in crate::ownership_checking::compilation_unit) direct_call_loan_ends:
        Vec<super::super::UnitDirectCallLoanEndFact>,
    pub(in crate::ownership_checking::compilation_unit) temporary_argument_unwinds:
        super::drop_planner::TemporaryArgumentUnwinds,
    pub(in crate::ownership_checking::compilation_unit) string_clone_loan_ends:
        Vec<crate::ownership_checking::UnitStringCloneLoanEndFact>,
    pub(in crate::ownership_checking::compilation_unit) loans: Vec<UnitLoanFact>,
    pub(in crate::ownership_checking::compilation_unit) nested_ranges:
        BTreeMap<UnitSymbolId, crate::ownership_checking::NestedRangeBinding>,
    pub(in crate::ownership_checking::compilation_unit) checked_indexed_local:
        Option<super::super::indexed_borrow_preparation::CheckedIndexedLocalPair>,
    pub(in crate::ownership_checking::compilation_unit) indexed_borrow_preparation:
        Option<super::super::IndexedBorrowPreparation>,
    pub(in crate::ownership_checking::compilation_unit) borrow_results:
        crate::ownership_checking::borrow_result::UnitBorrowResults,
    pub(in crate::ownership_checking::compilation_unit) box_shared_arguments:
        BTreeMap<UnitExpressionId, Option<super::super::UnitBoxSharedArgumentFact>>,
    pub(in crate::ownership_checking::compilation_unit) value_deliveries:
        Vec<UnitValueDeliveryFact>,
    pub(in crate::ownership_checking::compilation_unit) receiver_facts:
        Vec<UnitReceiverOwnershipFact>,
    pub(in crate::ownership_checking::compilation_unit) conditional_receiver_deliveries:
        Vec<UnitConditionalReceiverDeliveryFact>,
    pub(in crate::ownership_checking::compilation_unit) rc_effects: Vec<UnitRcOwnershipEffect>,
    pub(in crate::ownership_checking::compilation_unit) construction_plans:
        Vec<UnitConstructionOwnershipPlan>,
    pub(in crate::ownership_checking::compilation_unit) non_null_assertions:
        Vec<UnitNonNullAssertionOwnershipPlan>,
    pub(in crate::ownership_checking::compilation_unit) nullable_whens:
        Vec<super::super::UnitNullableWhenOwnershipPlan>,
    pub(in crate::ownership_checking::compilation_unit) field_replacements:
        Vec<crate::ownership_checking::UnitFieldReplaceOwnershipPlan>,
    pub(in crate::ownership_checking::compilation_unit) ownership_primitives:
        Vec<crate::ownership_checking::UnitOwnershipPrimitiveOwnershipPlan>,
    pub(in crate::ownership_checking::compilation_unit) drops: Vec<UnitDropFact>,
    pub(in crate::ownership_checking::compilation_unit) conditional_receiver_drops:
        Vec<UnitConditionalReceiverDropFact>,
    pub(in crate::ownership_checking::compilation_unit) deferred: Vec<UnitOwnershipDeferredFact>,
}

impl Analysis {
    /// Never takes dataflow execution authority from the refused candidate.
    pub(in crate::ownership_checking::compilation_unit) fn rejected(
        diagnostic: Diagnostic,
    ) -> Self {
        Self {
            pending_owned_aborts: Vec::new(),
            conditional_break_pending: Default::default(),
            named_direct: Default::default(),
            rotation: Default::default(),
            same_backing_ranges: Default::default(),
            finite_loop: Default::default(),
            mixed_owned_breaks: Default::default(),
            mixed_owned_wrappers: Default::default(),
            comma_when: Default::default(),
            alternative_terminals: Default::default(),
            common_backing_choices: Default::default(),
            replacement_choices: Default::default(),
            previous_picks: Default::default(),
            owned_conditional_aliases: Default::default(),
            nested_callable_choices: Default::default(),
            conditional_aliases: Default::default(),
            callback_prefixes: Default::default(),
            named_callable_prefixes: Default::default(),
            computed_callee_retirements: Default::default(),
            guarded_capture_inputs: Default::default(),
            #[cfg(feature = "d10-catalog-experiment")]
            source_collection_ledger:
                super::super::d10_catalog_experiment::SourceCollectionLedger::new(
                    Default::default(),
                    Vec::new(),
                    &[],
                    &[],
                ),
            #[cfg(feature = "d10-catalog-experiment")]
            split_source_catalogs: Default::default(),
            #[cfg(feature = "d10-catalog-experiment")]
            analysis_owner: Default::default(),
            #[cfg(feature = "d10-catalog-experiment")]
            catalogs: Default::default(),
            #[cfg(feature = "d10-catalog-experiment")]
            loop_catalogs: Default::default(),
            #[cfg(feature = "d10-catalog-experiment")]
            nested_catalogs: Default::default(),
            #[cfg(feature = "d10-catalog-experiment")]
            dual_nested_catalogs: Default::default(),
            #[cfg(feature = "d10-catalog-experiment")]
            after_child_catalogs: Default::default(),
            #[cfg(feature = "d10-catalog-experiment")]
            wrapped_dual_catalogs: Default::default(),
            #[cfg(feature = "d10-catalog-experiment")]
            wrapped_after_child_catalogs: Default::default(),
            no_carry: Default::default(),
            borrow_return_origins: Default::default(),
            callable_provenance: Default::default(),
            iteration_conditional_scopes: Default::default(),
            iteration_owner_scopes: Default::default(),
            iteration_loan_ends: Default::default(),
            iterations: Default::default(),
            map_iterations: Default::default(),
            map_iteration_templates: Default::default(),
            iteration_templates: Default::default(),
            iteration_required_exits: Default::default(),
            visited_lambdas: Default::default(),
            short_circuits: Default::default(),
            constant_materializations: Default::default(),
            diagnostics: vec![diagnostic],
            formed_owned_locals: Default::default(),
            owner_observations: Default::default(),
            receiver_call_prefix_ends: Default::default(),
            receiver_call_return_ends: Default::default(),
            exclusive_call_prefix_ends: Default::default(),
            borrow_call_prefix_ends: Default::default(),
            borrow_call_handoffs: Default::default(),
            borrow_call_transports: Default::default(),
            conditional_range_seals: Default::default(),
            paired_range_retirements: Default::default(),
            return_borrow_retirements: Default::default(),
            borrow_binding_transports: Default::default(),
            borrow_forward_transports: Default::default(),
            loan_action_observations: Default::default(),
            direct_call_loan_ends: Default::default(),
            temporary_argument_unwinds: Default::default(),
            string_clone_loan_ends: Default::default(),
            loans: Default::default(),
            indexed_borrow_preparation: None,
            checked_indexed_local: None,
            borrow_results: Default::default(),
            box_shared_arguments: Default::default(),
            nested_ranges: Default::default(),
            value_deliveries: Default::default(),
            receiver_facts: Default::default(),
            conditional_receiver_deliveries: Default::default(),
            rc_effects: Default::default(),
            construction_plans: Default::default(),
            non_null_assertions: Default::default(),
            nullable_whens: Default::default(),
            field_replacements: Default::default(),
            ownership_primitives: Default::default(),
            drops: Default::default(),
            indexed_copy_reads: Default::default(),
            prepared_partial_resources: Default::default(),
            prepared_loop_resources: Default::default(),
            conditional_receiver_drops: Default::default(),
            deferred: Default::default(),
        }
    }
}
