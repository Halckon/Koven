//! Source-local checker state; behavior and construction remain in the dataflow modules.
use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) struct Checker<'a> {
    pub(super) mixed_loop: Option<&'a crate::ownership_checking::mixed_loop_cleanup::Capture>,
    pub(super) conditional_alias: conditional_alias::Observations,
    pub(super) conditional_for_escape: Option<Box<escape_witness::ConditionalForExit>>,
    pub(super) conditional_while_zero:
        Option<(crate::type_checking::UnitStatementId, UnitSymbolId)>,
    pub(super) replacement_choice: replacement_choice::Observations,
    pub(super) callback_prefix: callback_prefix::Observations,
    pub(super) named_callable_prefix: Option<named_callable_prefix::Scope>,
    pub(super) named_callable_prefixes:
        BTreeMap<UnitExpressionId, Option<named_callable_prefix::Witness>>,
    pub(super) computed_callee_site: Option<computed_callee::Site>,
    pub(super) computed_callee_retirements:
        BTreeMap<UnitExpressionId, Option<computed_callee::Retirement>>,
    pub(super) guarded_capture_site: Option<guarded_capture_incoming::Site>,
    pub(super) guarded_capture_inputs:
        BTreeMap<UnitExpressionId, Option<guarded_capture_incoming::Pair>>,
    pub(super) nested_shared: Option<drop_planner::nested_shared::Request>,
    pub(super) nullable_recurrence:
        std::cell::RefCell<Option<Box<drop_planner::nullable_recurrence::Watch>>>,
    pub(super) active_indexed_copy_use: Option<ExpressionId>,
    pub(super) indexed_caller_item: Option<crate::type_checking::UnitItemId>,
    pub(super) indexed_copy_reads: BTreeMap<UnitExpressionId, UnitSymbolId>,
    pub(super) indexed_lexical_index: Option<&'a borrow_binding::indexed_lexical::Index>,
    pub(super) indexed_lexical_formed: BTreeSet<UnitSymbolId>,
    pub(super) indexed_lexical_committed:
        BTreeMap<UnitExpressionId, Option<borrow_binding::indexed_lexical::Candidate>>,
    pub(super) element_field_reads:
        BTreeMap<UnitExpressionId, element_field_read::ElementFieldRead>,
    pub(super) indexed_publication_obligations:
        Option<Vec<borrow_result::IndexedBorrowPublicationObligation>>,
    pub(super) test_state: flow::CheckerTestState,
    pub(super) same_backing_ranges:
        BTreeMap<crate::type_checking::UnitItemId, drop_planner::SameBackingScope>,
    pub(super) paired_guard_receipts: BTreeMap<UnitExpressionId, UnitExpressionId>,
    pub(super) active_same_backing_item: Option<crate::type_checking::UnitItemId>,
    pub(super) borrow_call_admission: std::cell::OnceCell<borrow_call_admission::AdmissionIndex>,
    pub(super) conditional_scope:
        Option<inline_range_custody::conditional_custody_tracker::Tracker>,
    pub(super) mixed_single_backing_sites:
        BTreeMap<UnitExpressionId, Option<inline_range_custody::mixed_return::MixedRangeSite>>,
    pub(super) mixed_range_tails:
        std::cell::OnceCell<BTreeMap<UnitExpressionId, [ExpressionId; 2]>>,
    pub(super) mixed_range_returns:
        BTreeMap<UnitExpressionId, Option<inline_range_custody::mixed_return::MixedRangeSite>>,
    pub(super) list_return_pairs: std::cell::RefCell<
        BTreeMap<UnitExpressionId, Option<borrow_call_use::return_argument_shape::pair::Pair>>,
    >,
    pub(super) direct_return_borrow_callers:
        std::cell::OnceCell<BTreeMap<UnitExpressionId, ItemId>>,
    pub(super) loop_spans: loop_spans::LoopSpans,
    pub(super) loop_accesses: Vec<loop_carried_capture::LoopAccess>,
    // Exact source-local control and its terminal returns, for a single producer/consumer pair.
    pub(super) return_borrow_candidates: BTreeMap<
        (UnitExpressionId, UnitExpressionId),
        (ExpressionId, ExpressionId, Option<ExpressionId>),
    >,
    pub(super) list_forms: Option<&'a list_forms::ListForms>,
    pub(super) callable_sources: &'a mut callable_provenance::Collection,
    pub(super) iterations: BTreeMap<
        crate::type_checking::UnitStatementId,
        crate::ownership_checking::UnitIterationOwnershipPlan,
    >,
    pub(super) map_iterations: BTreeMap<
        crate::type_checking::UnitStatementId,
        crate::ownership_checking::UnitMapIterationOwnershipPlan,
    >,
    pub(super) entered_calls: std::collections::BTreeSet<UnitExpressionId>,
    pub(super) interpolation_evaluations:
        super::super::super::callable_provenance::InterpolationEvaluations,
    pub(super) call_dispatch: BTreeMap<UnitExpressionId, bool>,
    pub(super) completed_arguments: std::collections::BTreeSet<UnitExpressionId>,
    pub(super) visited_lambdas: std::collections::BTreeSet<UnitExpressionId>,
    pub(super) constant_control: bool,
    /// 普通规划推迟后，按 ADR-0053 以条件槽重跑。
    pub(super) conditional_slots: bool,
    /// 条件槽重跑：每个循环体的回边上可能已移走的绑定，以循环体语句为键。
    pub(super) loop_moved: BTreeMap<usize, BTreeSet<UnitSymbolId>>,
    pub(super) exact_guard_scope: Option<neutral_guard::ExactGuardScope>,
    pub(super) short_circuits:
        BTreeMap<UnitExpressionId, super::super::constant::UnitShortCircuitPlan>,
    pub(super) constant_materializations:
        BTreeMap<UnitExpressionId, super::super::constant::UnitConstantMaterializationPlan>,
    pub(super) sources: &'a SourceMap,
    pub(super) parsed: &'a ParsedFile,
    pub(super) parsed_sources:
        Option<&'a std::collections::HashMap<crate::source::SourceId, &'a ParsedFile>>,
    pub(super) cf_factory_constructions: Option<&'a ConstructionDescriptors>,
    pub(super) cf_project_pair: Option<[crate::source::SourceId; 2]>,
    pub(super) source_unit: SourceUnitId,
    pub(super) names: &'a CompilationUnitNames,
    pub(super) typed: &'a CompilationUnitTypes,
    pub(super) bindings: &'a BTreeMap<UnitSymbolId, UnitOwnershipBindingDescriptor>,
    pub(super) capture_index: &'a closure::CaptureIndex<'a>,
    pub(super) closures: &'a [UnitClosureDescriptor],
    pub(super) transferabilities: &'a [Transferability],
    pub(super) construction_descriptors: &'a BTreeMap<UnitExpressionId, UnitConstructionDescriptor>,
    pub(super) references_by_span: BTreeMap<(usize, usize), UnitSymbolId>,
    pub(super) symbols_by_span: BTreeMap<(usize, usize), UnitSymbolId>,
    pub(super) variable_kinds: BTreeMap<UnitSymbolId, VariableKind>,
    pub(super) field_kinds: &'a BTreeMap<UnitSymbolId, VariableKind>,
    pub(super) contracts_by_call:
        BTreeMap<UnitExpressionId, Vec<UnitCallArgumentOwnershipContract>>,
    pub(super) receiver_contracts_by_call:
        BTreeMap<UnitExpressionId, UnitCallReceiverOwnershipContract>,
    pub(super) current_receiver: Option<ReceiverContext>,
    pub(super) checking_borrow_return: bool,
    pub(super) nested_borrow_returns: nested_borrow_return::Returns,
    pub(super) nested_range: inline_range_custody::nested_range_binding::Selection,
    pub(super) allowed_borrow_call: Option<ExpressionId>,
    pub(super) map_receiver_propagation: Option<UnitExpressionId>,
    pub(super) map_receiver_requires: std::cell::OnceCell<
        BTreeMap<UnitExpressionId, Option<crate::type_checking::UnitMapRequireValueDescriptor>>,
    >,
    pub(super) inline_range: Option<inline_range_custody::Scope>,
    pub(super) no_carry: Option<no_carry::Session>,
    pub(super) no_carry_prefix: no_carry_prefix::Evidence,
    pub(super) no_carry_proofs: Vec<crate::ownership_checking::loop_no_carry::Proof<UnitSymbolId>>,
    pub(super) borrow_results: crate::ownership_checking::borrow_result::UnitBorrowResults,
    pub(super) box_shared_arguments:
        BTreeMap<UnitExpressionId, Option<super::super::UnitBoxSharedArgumentFact>>,
    pub(super) range_use_slots: BTreeMap<UnitExpressionId, usize>,
    pub(super) range_producers: crate::ownership_checking::range_producer::UnitRangeProducers,
    pub(super) normal_member_receivers: borrow_call_use::normal_member::Receivers,
    pub(super) member_return_guards:
        BTreeMap<(UnitExpressionId, UnitExpressionId), UnitExpressionId>,
    pub(super) range_join_arm: Option<traversal::RangeJoinArm>,
    pub(super) alias_range_replacement: Option<traversal::alias_range_replacement::Site>,
    pub(super) independent_range_arm: Option<traversal::IndependentRangeArm>,
    pub(super) current_borrow_return: Option<borrow_result::BorrowReturnContext>,
    pub(super) borrow_return_origins:
        Vec<crate::ownership_checking::BorrowReturnOriginFact<UnitExpressionId, UnitLoanTarget>>,
    pub(super) expression_live_after: Vec<std::collections::BTreeSet<UnitSymbolId>>,
    pub(super) branch_capture_releases: closure::BranchCaptureReleases,
    pub(super) branch_release_holders: BTreeSet<UnitSymbolId>,
    pub(super) call_capture_sources: closure::CallCaptureSources,
    pub(super) if_branch_live_in: BTreeMap<usize, [std::collections::BTreeSet<UnitSymbolId>; 2]>,
    pub(super) when_entry_live_in:
        BTreeMap<(usize, usize), std::collections::BTreeSet<UnitSymbolId>>,
    pub(super) statement_live_after: Vec<std::collections::BTreeSet<UnitSymbolId>>,
    pub(super) non_fallthrough_whiles: std::collections::BTreeSet<usize>,
    pub(super) loop_has_exit: BTreeMap<usize, bool>,
    pub(super) codes: Codes,
    pub(super) diagnostics: &'a mut Vec<Diagnostic>,
    pub(super) formed_owned_locals: Vec<UnitSymbolId>,
    // This Checker alone appends loans while analyzing one source.
    pub(super) source_loan_base: usize,
    pub(super) source_delivery_base: usize,
    pub(super) source_construction_base: usize,
    pub(super) lp_composite_constructions:
        std::cell::OnceCell<BTreeMap<UnitExpressionId, Option<usize>>>,
    pub(super) unit_imported_grouped_field_rows:
        Option<&'a std::cell::OnceCell<imported_grouped_field_index::Rows>>,
    pub(super) imported_grouped_field_rows: std::cell::OnceCell<imported_grouped_field_index::Rows>,
    pub(super) imported_grouped_field_bodies:
        std::cell::OnceCell<BTreeMap<UnitExpressionId, Option<ItemId>>>,
    pub(super) unit_relay_roots: Option<&'a std::cell::OnceCell<thin_relay_index::RelayRoots>>,
    pub(super) relay_roots: std::cell::OnceCell<thin_relay_index::RelayRoots>,
    pub(super) relay_deliveries: std::cell::OnceCell<thin_relay_index::RelayDeliveries>,
    pub(super) fresh_list_body: fresh_list_body::Session,
    pub(super) loans: &'a mut Vec<UnitLoanFact>,
    pub(super) value_deliveries: &'a mut Vec<UnitValueDeliveryFact>,
    // As with loans, only this source's receiver observations can be rolled back.
    pub(super) source_receiver_base: usize,
    pub(super) receiver_facts: &'a mut Vec<UnitReceiverOwnershipFact>,
    pub(super) receiver_activations: Vec<UnitReceiverOwnershipFact>,
    pub(super) conditional_receiver_deliveries: &'a mut Vec<UnitConditionalReceiverDeliveryFact>,
    pub(super) rc_effects: &'a mut Vec<UnitRcOwnershipEffect>,
    pub(super) construction_plans: &'a mut Vec<UnitConstructionOwnershipPlan>,
    pub(super) non_null_assertions: &'a mut Vec<UnitNonNullAssertionOwnershipPlan>,
    pub(super) ownership_primitives:
        Vec<crate::ownership_checking::UnitOwnershipPrimitiveOwnershipPlan>,
    pub(super) field_replacements: Vec<crate::ownership_checking::UnitFieldReplaceOwnershipPlan>,
    pub(super) checker_deferred: Vec<UnitOwnershipDeferredFact>,
    pub(super) nullable_whens: nullable_when::Collection,
}
