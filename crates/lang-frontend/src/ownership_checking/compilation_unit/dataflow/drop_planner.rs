mod analysis;
mod when_terminal_take;
use analysis::{plan_with_named_observation, plan_with_observations};
mod action_source;
pub(super) mod alternative_terminal_lane;
mod assignment;
mod binding;
mod borrow_binding_transport;
mod borrow_call_handoff;
mod borrow_forward_transport;
mod borrow_result;
mod borrow_transport;
mod bounded_forward_plan;
mod branch_forward_scope;
mod call_loan_end;
pub(in crate::ownership_checking::compilation_unit) mod callback_prefix_cleanup;
pub(in crate::ownership_checking::compilation_unit) mod computed_callee_cleanup;
pub(in crate::ownership_checking::compilation_unit) mod conditional_alias_cleanup;
mod control;
#[cfg(test)]
mod lp01_observation;
mod nested_borrow_return;
pub(in crate::ownership_checking::compilation_unit) mod when_resource;

mod completed_break;
mod completed_continue;
pub(in crate::ownership_checking::compilation_unit) mod direct_replacement;
mod expression;
mod field_read;
pub(in crate::ownership_checking::compilation_unit) mod finite_selected_loop_plan;
pub(super) mod guarded_teardown;
mod item_traversal;
mod iteration;
mod lambda;
mod loan_auxiliary_binding_region;
mod loan_binding_region;
mod loan_bounded_forward_region;
mod loan_branch_forward_region;
mod loan_child_region;
mod loan_consumer_region;
mod loan_forward_region;
mod loan_loop_invariant;
mod loan_named_region;
mod loan_nested_forward_region;
mod loan_provenance;
mod loan_receiver_region;
mod loan_region;
mod loop_invariant_capture;
mod map;

pub(super) mod mixed_owned_wrapper;
mod mixed_range;
mod model;
pub(in crate::ownership_checking::compilation_unit) mod named_callable_cleanup;
mod nested_forward_scope;
pub(in crate::ownership_checking::compilation_unit) mod nested_shared;
pub(super) mod no_carry_exit;
mod nullable_comparison;
pub(in crate::ownership_checking::compilation_unit) mod nullable_recurrence;
mod owner_cleanup;
mod owner_transport;
pub(in crate::ownership_checking::compilation_unit) mod paired_range_association;
mod partial_resource;
mod private_list_iteration;
mod skipped_direct;
pub(super) use paired_range_association::same_backing::Scope as SameBackingScope;
pub(super) mod nested_range_binding;
mod pending_call;
pub use pending_call::UnitThinOwnedDelivery;
pub(in crate::ownership_checking::compilation_unit) use pending_call::{
    publish_thin_owned_deliveries, retain_direct_only_relays,
};
pub(in crate::ownership_checking::compilation_unit) mod pending_owned_abort;
mod receiver_loan_end;
pub(in crate::ownership_checking::compilation_unit) mod replacement_choice;
mod resource;
mod root_traversal;
#[cfg(test)]
mod selected_capture_replay;
mod short_circuit;
mod string;
mod string_when;

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    ast::{ExpressionId, ItemId, StatementId},
    name_resolution::UnitSymbolId,
    parser::{BinaryOperator, Expression, FunctionBody, FunctionForm, Item, Statement, StringPart},
    type_checking::{
        BuiltinType, Copyability, DestructuringMode, ExpressionCategory, NominalKind,
        ParameterMode, UnitCallReceiverOrigin, UnitExpressionId, UnitStatementId, UnitTypeKind,
    },
};

use crate::ownership_checking::{
    ClosureCaptureEffect, ClosureCaptureMode, OwnershipDeferredReason, UnitClosureCaptureSource,
    UnitConditionalReceiverDropFact, UnitDropFact, UnitOwnershipDeferredFact,
};

use super::{Checker, OwnershipCheckingError, UnitCallArgumentOwnershipKind, liveness, span_key};
use model::{
    DropExpressionUse, OwnedThis, OwnedValue, PlannerConditionalReceiverDropFact, PlannerDropFact,
    PlannerDropPoint, PlannerDropTarget, StringOperandDrop, ValueState, marker_span,
    merge_value_states,
};

#[derive(Default, Debug, PartialEq, Eq)]
pub(super) struct Analysis {
    pub(super) lexical_alias_replacements: Vec<
        crate::ownership_checking::borrow_result::LexicalAliasReplacement<
            UnitExpressionId,
            UnitSymbolId,
        >,
    >,
    pub(super) thin_owned_deliveries: Vec<UnitThinOwnedDelivery>,
    pub(super) pending_owned_aborts: Vec<pending_owned_abort::UnitPendingOwnedCallable>,
    pub(super) nested_return_seals: BTreeSet<UnitExpressionId>,
    pub(super) nested_range: Option<(UnitSymbolId, crate::ownership_checking::NestedRangeBinding)>,
    pub(super) direct_shared: Option<
        Box<(
            Box<direct_replacement::Receipt>,
            direct_replacement::Projection,
        )>,
    >,
    pub(super) finite_loop: Option<crate::ownership_checking::UnitSelectedOwnedLoop>,
    pub(super) mixed_owned_wrappers: Vec<mixed_owned_wrapper::Completed>,
    pub(super) mixed_break_completed: Vec<mixed_owned_wrapper::mixed_break_site::BreakCompleted>,
    pub(super) comma_when: Vec<crate::ownership_checking::UnitCommaWhenCleanup>,
    pub(super) alternative_terminals: Vec<alternative_terminal_lane::TerminalPlanPair>,
    pub(super) common_backing_choices: Vec<replacement_choice::common_backing::Receipt>,
    pub(super) replacement_choices: Vec<replacement_choice::Receipt>,
    pub(super) previous_picks: Vec<conditional_alias_cleanup::PreviousPickReceipt>,
    pub(super) owned_conditional_aliases: Vec<conditional_alias_cleanup::OwnedReceipt>,
    pub(super) nested_callable_choices: Vec<conditional_alias_cleanup::NestedReceipt>,
    pub(super) conditional_aliases: Vec<conditional_alias_cleanup::Receipt>,
    pub(super) retained_aliases: Vec<conditional_alias_cleanup::RetainedReceipt>,
    pub(super) map_callback_choices: Vec<crate::ownership_checking::UnitMapCallbackChoice>,
    pub(super) callback_prefixes: Vec<callback_prefix_cleanup::Receipt>,
    pub(super) named_callable_prefixes: Vec<named_callable_cleanup::Receipt>,
    pub(super) computed_callee_retirements: Vec<computed_callee_cleanup::Receipt>,
    pub(super) guarded_capture_inputs: Vec<guarded_teardown::Receipt>,

    pub(super) iteration_conditional_scopes:
        Vec<(UnitConditionalReceiverDropFact, Vec<UnitStatementId>)>,
    pub(super) iteration_owner_scopes: Vec<(
        UnitStatementId,
        crate::ownership_checking::UnitDropTarget,
        bool,
    )>,
    pub(super) iteration_loan_ends: Vec<(
        crate::ownership_checking::UnitDropPoint,
        crate::ownership_checking::UnitIterationCleanupAction,
    )>,
    pub(super) iterations: Vec<crate::ownership_checking::UnitIterationOwnershipPlan>,
    pub(super) map_iterations: Vec<crate::ownership_checking::UnitMapIterationOwnershipPlan>,
    pub(super) iteration_required_exits: Vec<(
        UnitStatementId,
        crate::ownership_checking::UnitIterationExitKind,
        crate::ownership_checking::UnitDropPoint,
    )>,
    pub(super) no_carry: no_carry_exit::Receipts,
    pub(super) owner_observations: Vec<crate::ownership_checking::UnitOwnerObservation>,
    pub(super) receiver_call_prefix_ends:
        Vec<crate::ownership_checking::UnitReceiverCallPrefixEndFact>,
    pub(super) receiver_call_return_ends:
        Vec<crate::ownership_checking::UnitReceiverCallReturnEndFact>,
    pub(super) exclusive_call_prefix_ends:
        Vec<crate::ownership_checking::UnitExclusiveCallPrefixEndFact>,
    pub(super) borrow_call_prefix_ends: Vec<crate::ownership_checking::UnitBorrowCallPrefixEndFact>,
    pub(super) borrow_call_handoffs: Vec<crate::ownership_checking::UnitBorrowCallHandoffFact>,
    pub(super) borrow_call_transports: Vec<crate::ownership_checking::UnitBorrowCallTransportFact>,
    pub(super) conditional_range_seals: Vec<conditional_custody::Seal>,
    pub(super) paired_range_retirements:
        Vec<super::super::paired_range_retirement::PairedRangeRetirement>,
    pub(super) return_borrow_retirements: Vec<super::super::loan::ReturnBorrowRetirement>,
    pub(super) borrow_binding_transports:
        Vec<crate::ownership_checking::UnitBorrowBindingTransportFact>,
    pub(super) borrow_forward_transports:
        Vec<crate::ownership_checking::UnitBorrowForwardTransportFact>,
    pub(super) loan_action_observations: Vec<crate::ownership_checking::UnitLoanActionObservation>,
    pub(super) direct_call_loan_ends: Vec<crate::ownership_checking::UnitDirectCallLoanEndFact>,
    pub(super) temporary_argument_unwinds: TemporaryArgumentUnwinds,
    pub(super) string_clone_loan_ends: Vec<crate::ownership_checking::UnitStringCloneLoanEndFact>,
    pub(super) drops: Vec<UnitDropFact>,
    pub(super) conditional_receiver_drops: Vec<UnitConditionalReceiverDropFact>,
    pub(super) deferred: Vec<UnitOwnershipDeferredFact>,
    pub(super) when_observation: Option<Box<when_resource::PreparedWhenResource>>,
    pub(super) prepared_partial_resources:
        BTreeMap<UnitExpressionId, super::super::PreparedPartialResource>,
    pub(super) prepared_loop_resources:
        BTreeMap<UnitExpressionId, super::super::PreparedLoopResource>,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct TemporaryArgumentUnwinds {
    pub(in crate::ownership_checking::compilation_unit) class_results:
        Vec<crate::ownership_checking::UnitDirectCallLoanEndFact>,
    pub(in crate::ownership_checking::compilation_unit) singleton_temporaries:
        Vec<crate::ownership_checking::UnitDirectCallLoanEndFact>,
}

impl TemporaryArgumentUnwinds {
    pub(super) fn extend(&mut self, other: Self) {
        self.class_results.extend(other.class_results);
        self.singleton_temporaries
            .extend(other.singleton_temporaries);
    }
}

mod element_read;
mod entry;
mod extension_property;
use entry::IndexedCallerTrace;
#[cfg(test)]
use entry::plan_with_owner_observation;
pub(super) use entry::{capture_indexed_caller, plan, plan_direct};

mod indexed_formal;
mod inherited_shared_site;
mod shared_index;
use shared_index::PlannerIndex;

type PlannerLiveness = PlannerIndex<liveness::Liveness>;

struct DropPlanner<'a, 'checker> {
    function_tail: Option<ExpressionId>,
    indexed_formal: Option<indexed_formal::Site>,
    lexical_replacement: action_source::lexical_owned_sibling::Tracker,
    thin_owned_deliveries: BTreeMap<UnitExpressionId, Option<UnitThinOwnedDelivery>>,
    pending_owned_abort: pending_owned_abort::Tracker,
    nested_return_seals: BTreeMap<UnitExpressionId, bool>,
    nested_range_seal: Option<(
        UnitExpressionId,
        UnitSymbolId,
        crate::ownership_checking::NestedRangeBinding,
    )>,
    nested_local_planner: BTreeMap<UnitSymbolId, nested_borrow_return::LocalCustody>,
    nested_local_births: BTreeMap<UnitSymbolId, Option<model::OwnedValue>>,
    nested_local_ended: BTreeMap<UnitSymbolId, model::OwnedValue>,
    completed_break: Option<Box<completed_break::Watch>>,
    completed_continue: Option<Box<completed_continue::Watch>>,
    nullable_recurrence: Option<Box<nullable_recurrence::Watch>>,
    skipped_direct: Option<Box<skipped_direct::Watch>>,
    direct_exhaustion: Option<Box<direct_replacement::Watch>>,
    active_same_backing_scope: Option<&'a SameBackingScope>,
    mixed_owned_wrapper: Option<mixed_owned_wrapper::Transaction>,
    selected_loop: Option<Box<finite_selected_loop_plan::Transaction>>,
    isolated_conditional_break: Option<finite_selected_loop_plan::IsolatedBreakRoot>,
    completed_selected_loop: Option<
        Result<finite_selected_loop_plan::Plan, finite_selected_loop_plan::PlannerRejection>,
    >,
    mixed_break_active: Option<mixed_owned_wrapper::mixed_break_site::BreakTransaction>,
    mixed_break_completed: Vec<mixed_owned_wrapper::mixed_break_site::BreakCompleted>,
    mixed_owned_wrappers: Vec<mixed_owned_wrapper::Completed>,
    comma_when: when_terminal_take::Plans,
    alternative_terminal: Option<alternative_terminal_lane::Lane>,
    alternative_site: Option<alternative_terminal_lane::Site>,
    alternative_terminals: Vec<alternative_terminal_lane::TerminalPlanPair>,

    #[cfg(test)]
    return_lookup_probe: std::cell::Cell<[usize; 2]>,
    #[cfg(test)]
    carry_probe: Option<Vec<owner_transport::carry_probe::Visit>>,
    // Opt-in contiguous source-root boundaries; not a callable capability or filtered trace.
    #[cfg(test)]
    root_trace_ranges: Option<Vec<(crate::type_checking::UnitItemId, std::ops::Range<usize>)>>,
    #[cfg(test)]
    origin_probe: Option<Vec<owner_transport::origin_probe::Event>>,
    #[cfg(test)]
    lp01_observation: Option<lp01_observation::Probe>,
    #[cfg(test)]
    producer_catalog: Option<owner_transport::producer_catalog::Catalog>,
    scalar_entry: Option<owner_transport::loops::scalar_entry::Tracker>,
    no_carry_exit: no_carry_exit::Tracker,
    #[cfg(test)]
    owner_hook_probe: Option<Vec<crate::ownership_checking::UnitOwnerTransportEvent>>,
    #[cfg(test)]
    owner_control_probe: Option<Vec<owner_transport::loops::ControlVisit>>,
    owner_controls: owner_transport::loops::ControlStack,
    owner_observation_enabled: bool,
    owner_choice: Option<owner_transport::choice::ChoiceTransaction>,
    owner_loop: owner_transport::loops::ControlTransactions,
    owner_branch_depth: usize,
    owner_observation: Option<crate::ownership_checking::UnitOwnerObservation>,
    owner_observations: Vec<crate::ownership_checking::UnitOwnerObservation>,
    string_clone_loan_ends: Vec<crate::ownership_checking::UnitStringCloneLoanEndFact>,
    iteration_conditional_scopes: Vec<(UnitConditionalReceiverDropFact, Vec<UnitStatementId>)>,
    iteration_temporary_scopes: Vec<(
        UnitStatementId,
        crate::ownership_checking::UnitDropTarget,
        bool,
    )>,
    iteration_scope_depths: BTreeMap<UnitStatementId, usize>,
    borrow_binding_transports: Vec<crate::ownership_checking::UnitBorrowBindingTransportFact>,
    conditional_ranges: conditional_custody::Capture,
    mixed_ranges: mixed_range::MixedRanges,
    paired_range_terminals: BTreeMap<
        crate::type_checking::UnitExpressionId,
        Vec<super::super::paired_range_retirement::Terminal>,
    >,
    pending_borrow_handoffs: Vec<borrow_call_handoff::PendingHandoff>,
    borrow_source_unwind_actions: std::collections::BTreeSet<usize>,
    propagating_temporary_receivers: BTreeSet<UnitExpressionId>,
    iteration_actions: action_source::ActionSource,
    iteration_exits: Vec<(
        UnitStatementId,
        crate::ownership_checking::UnitIterationExitKind,
        PlannerDropPoint,
    )>,
    planned_iterations: std::collections::BTreeSet<UnitStatementId>,
    private_list_iteration: private_list_iteration::Site,
    resource_deferred: Vec<UnitOwnershipDeferredFact>,
    partial_resource: partial_resource::Preparation,
    call_return_copy_source: Option<UnitSymbolId>,
    reselected_assignment: Option<ExpressionId>,
    rc_projection_scope: Option<ExpressionId>,
    alias_cleanup: conditional_alias_cleanup::Plans<'a>,
    replacement_choice: replacement_choice::Plans<'a>,
    common_backing: replacement_choice::CommonPlans<'a>,
    callback_cleanup: callback_prefix_cleanup::Scope,
    named_callable_cleanup: named_callable_cleanup::Scope,
    computed_callee: computed_callee_cleanup::Scope,
    guarded_teardown: guarded_teardown::Scope,
    checker: &'a Checker<'checker>,
    return_reads: PlannerIndex<BTreeSet<UnitExpressionId>>,
    range_use_index: PlannerIndex<borrow_result::RangeUseIndex<'a>>,
    range_upstream_index: PlannerIndex<borrow_result::RangeUseIndex<'a>>,
    borrow_consumer_uses: PlannerIndex<std::cell::OnceCell<borrow_transport::ConsumerUses<'a>>>,
    pending_loan_registrations:
        PlannerIndex<std::cell::OnceCell<iteration::ArgumentRegistrations<'a>>>,
    pending_receiver_registrations:
        PlannerIndex<std::cell::OnceCell<iteration::ReceiverRegistrations<'a>>>,
    receiver_activation_index: PlannerIndex<
        BTreeMap<
            UnitExpressionId,
            Option<&'a crate::ownership_checking::UnitReceiverOwnershipFact>,
        >,
    >,
    loan_provenance: PlannerIndex<std::cell::OnceCell<loan_provenance::LoanProvenance>>,
    loan_region_index: PlannerIndex<std::cell::OnceCell<loan_region::AdmissionIndex>>,
    borrow_forward_index: PlannerIndex<std::cell::OnceCell<loan_provenance::BorrowForwardIndex>>,
    liveness: PlannerLiveness,
    facts: Vec<PlannerDropFact>,
    conditional_receiver_facts: Vec<PlannerConditionalReceiverDropFact>,
    loop_boundaries: Vec<usize>,
    /// 从外到内的循环语句范围，用于判断外层值是否在循环内出现过。
    loop_spans: Vec<crate::source::Span>,
    scope_depth: usize,
    binding_depths: BTreeMap<UnitSymbolId, usize>,
}

impl<'a, 'checker> DropPlanner<'a, 'checker> {
    fn new(checker: &'a Checker<'checker>, liveness: impl Into<PlannerLiveness>) -> Self {
        Self::with_indices(checker, liveness.into(), None)
    }

    fn with_indices(
        checker: &'a Checker<'checker>,
        liveness: PlannerLiveness,
        mut parent: Option<&mut Self>,
    ) -> Self {
        macro_rules! index {
            ($field:ident, $build:expr) => {
                match parent.as_deref_mut() {
                    Some(existing) => existing.$field.share(),
                    None => ($build).into(),
                }
            };
        }
        macro_rules! plan {
            ($field:ident, $build:expr) => {
                match parent.as_deref_mut() {
                    Some(existing) => existing.$field.fork_empty(),
                    None => $build,
                }
            };
        }
        Self {
            lexical_replacement: Default::default(),
            nested_return_seals: BTreeMap::new(),
            nested_range_seal: None,
            nested_local_planner: BTreeMap::new(),
            nested_local_births: BTreeMap::new(),
            nested_local_ended: BTreeMap::new(),
            #[cfg(test)]
            return_lookup_probe: Default::default(),
            #[cfg(test)]
            carry_probe: None,
            #[cfg(test)]
            root_trace_ranges: None,
            #[cfg(test)]
            origin_probe: None,
            #[cfg(test)]
            lp01_observation: None,
            #[cfg(test)]
            producer_catalog: None,
            active_same_backing_scope: None,
            mixed_owned_wrapper: None,

            direct_exhaustion: None,
            nullable_recurrence: None,
            completed_break: None,
            completed_continue: None,
            skipped_direct: None,
            selected_loop: None,
            isolated_conditional_break: None,
            completed_selected_loop: None,
            mixed_break_active: None,
            mixed_break_completed: Vec::new(),
            mixed_owned_wrappers: Vec::new(),
            comma_when: Default::default(),
            alternative_terminal: None,
            thin_owned_deliveries: Default::default(),
            pending_owned_abort: Default::default(),
            alternative_site: None,
            alternative_terminals: Vec::new(),
            scalar_entry: None,
            no_carry_exit: no_carry_exit::Tracker::default(),
            #[cfg(test)]
            owner_hook_probe: None,
            #[cfg(test)]
            owner_control_probe: None,
            owner_controls: owner_transport::loops::ControlStack::default(),
            owner_observation_enabled: true,
            owner_choice: None,
            owner_loop: owner_transport::loops::ControlTransactions::default(),
            owner_branch_depth: 0,
            owner_observation: None,
            owner_observations: Vec::new(),
            string_clone_loan_ends: Vec::new(),
            iteration_conditional_scopes: Vec::new(),
            iteration_temporary_scopes: Vec::new(),
            iteration_scope_depths: BTreeMap::new(),
            iteration_actions: action_source::ActionSource::default(),
            borrow_binding_transports: Vec::new(),
            function_tail: None,
            indexed_formal: None,
            conditional_ranges: conditional_custody::Capture::new(
                checker.expected_conditional_sites(),
            ),
            mixed_ranges: mixed_range::MixedRanges::new(&checker.mixed_range_returns),
            paired_range_terminals: BTreeMap::new(),
            pending_borrow_handoffs: Vec::new(),
            borrow_source_unwind_actions: std::collections::BTreeSet::new(),
            propagating_temporary_receivers: BTreeSet::new(),
            iteration_exits: Vec::new(),
            planned_iterations: std::collections::BTreeSet::new(),
            private_list_iteration: Default::default(),
            resource_deferred: Vec::new(),
            partial_resource: Default::default(),
            call_return_copy_source: None,
            reselected_assignment: None,
            rc_projection_scope: None,
            alias_cleanup: plan!(
                alias_cleanup,
                conditional_alias_cleanup::Plans::new(checker)
            ),
            replacement_choice: plan!(replacement_choice, replacement_choice::Plans::new(checker)),
            common_backing: plan!(
                common_backing,
                replacement_choice::CommonPlans::new(checker)
            ),
            callback_cleanup: Default::default(),
            named_callable_cleanup: named_callable_cleanup::Scope::default(),
            computed_callee: computed_callee_cleanup::Scope::default(),
            guarded_teardown: guarded_teardown::Scope::default(),
            checker,
            // Both origin tables were sealed by the checker before planning.
            // Read is selected by exact source-qualified expression, not span
            // or declaration. An origin appearing in both tables still matches once.
            return_reads: index!(
                return_reads,
                checker
                    .borrow_return_origins
                    .iter()
                    .map(|fact| fact.expression())
                    .chain(
                        checker
                            .borrow_results
                            .range_returns
                            .iter()
                            .map(|fact| fact.expression()),
                    )
                    .collect::<BTreeSet<_>>()
            ),
            range_use_index: index!(
                range_use_index,
                borrow_result::index_range_uses(checker.borrow_results.range_uses())
            ),
            range_upstream_index: index!(
                range_upstream_index,
                borrow_result::index_range_upstream(checker.borrow_results.range_uses(),)
            ),
            borrow_consumer_uses: index!(borrow_consumer_uses, std::cell::OnceCell::new()),
            pending_loan_registrations: index!(
                pending_loan_registrations,
                std::cell::OnceCell::new()
            ),
            pending_receiver_registrations: index!(
                pending_receiver_registrations,
                std::cell::OnceCell::new()
            ),
            receiver_activation_index: index!(
                receiver_activation_index,
                receiver_loan_end::activation_index(&checker.receiver_activations,)
            ),
            loan_provenance: index!(loan_provenance, std::cell::OnceCell::new()),
            loan_region_index: index!(loan_region_index, std::cell::OnceCell::new()),
            borrow_forward_index: index!(borrow_forward_index, std::cell::OnceCell::new()),
            liveness,
            facts: Vec::new(),
            conditional_receiver_facts: Vec::new(),
            loop_boundaries: Vec::new(),
            loop_spans: Vec::new(),
            scope_depth: 0,
            binding_depths: BTreeMap::new(),
        }
    }

    fn statement_inner(
        &mut self,
        id: StatementId,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        self.check_owner_statement(id, state)?;
        match self
            .checker
            .parsed
            .ast()
            .statements()
            .get(id)?
            .payload()
            .clone()
        {
            Statement::Error => Ok(true),
            Statement::Block { elements }
            | Statement::LambdaBody { elements }
            | Statement::ControlBody { elements } => {
                let mixed = self.scope_depth == 0
                    && state.lambda.is_none()
                    && state.this.is_none()
                    && self.loop_boundaries.is_empty();
                if mixed {
                    self.mixed_break_active =
                        mixed_owned_wrapper::mixed_break_site::BreakSite::recognize(
                            self.checker,
                            id,
                        )
                        .map(|site| {
                            mixed_owned_wrapper::mixed_break_site::BreakTransaction::new(
                                site,
                                self.facts.len(),
                            )
                        });
                    self.mixed_owned_wrapper =
                        mixed_owned_wrapper::Site::recognize(self.checker, id, &elements).map(
                            |site| mixed_owned_wrapper::Transaction::new(site, self.facts.len()),
                        );
                }
                if mixed && let Some(active) = &self.mixed_break_active {
                    self.mixed_owned_wrapper = Some(mixed_owned_wrapper::Transaction::new(
                        active.site.producer,
                        self.facts.len(),
                    ));
                }
                let comma_when = self.scope_depth == 0
                    && state.lambda.is_none()
                    && state.this.is_none()
                    && self.loop_boundaries.is_empty()
                    && self.comma_when.begin(self.checker, id, &elements);
                let qualified_block = UnitStatementId::new(self.checker.source_unit, id);
                if matches!(
                    self.checker.parsed.ast().statements().get(id)?.payload(),
                    Statement::Block { .. }
                ) {
                    self.lexical_replacement.open(
                        qualified_block,
                        self.scope_depth == 1
                            && self.owner_branch_depth == 0
                            && self.loop_boundaries.is_empty()
                            && state.lambda.is_none(),
                    );
                }
                self.scope_depth += 1;
                let frame = self.scope_depth;
                self.start_conditional_break_scope(id);
                let mut remaining = elements.into_iter();
                while let Some(element) = remaining.next() {
                    action_source::lexical_owned_sibling::begin_sibling(
                        self,
                        qualified_block,
                        element,
                    );
                    let qualified = UnitStatementId::new(self.checker.source_unit, element);
                    let result = self.statement(element, state);
                    if !matches!(&result, Ok(true)) {
                        self.lexical_replacement.finish_sibling(qualified, false);
                        self.lexical_replacement.leave(qualified_block);
                    }
                    if !result? {
                        self.scope_depth -= 1;
                        self.comma_when.end(comma_when, false);
                        if mixed {
                            self.mixed_owned_wrapper = None;
                            self.mixed_break_active = None;
                        }
                        return Ok(false);
                    }
                    if let Some(completion) =
                        self.complete_conditional_break_scope(id, element, remaining.as_slice())
                    {
                        self.lexical_replacement.finish_sibling(qualified, false);
                        self.lexical_replacement.leave(qualified_block);
                        self.scope_depth -= 1;
                        self.comma_when.end(comma_when, completion);
                        if mixed {
                            self.mixed_owned_wrapper = None;
                            self.mixed_break_active = None;
                        }
                        return Ok(completion);
                    }
                    self.lexical_replacement.finish_sibling(qualified, true);
                }
                let close = self
                    .lexical_replacement
                    .close_start(qualified_block, &self.iteration_actions);
                self.drop_scope(frame, PlannerDropPoint::AfterStatement(id), state);
                self.scope_depth -= 1;
                self.lexical_replacement.closed(
                    qualified_block,
                    self.scope_depth,
                    close,
                    state,
                    &self.iteration_actions,
                );
                self.comma_when.end(comma_when, true);
                if mixed
                    && let Some(active) = self.mixed_break_active.take()
                    && let Some(prefix) = self.mixed_owned_wrapper.take()
                    && let Some(value) = active.finish(prefix, self.checker, &self.facts)
                {
                    self.mixed_break_completed.push(value);
                }
                if mixed
                    && let Some(active) = self.mixed_owned_wrapper.take()
                    && active.scope() == id
                    && let Some(complete) = active.finish(self.checker, &self.facts)
                {
                    self.mixed_owned_wrappers.push(complete);
                }
                Ok(true)
            }
            Statement::LocalVariable { declaration } => self.local_variable(id, declaration, state),
            Statement::LocalDestructuring { initializer, .. } => {
                let usage = self
                    .checker
                    .typed
                    .destructuring(UnitStatementId::new(self.checker.source_unit, id))
                    .map(|descriptor| match descriptor.mode() {
                        DestructuringMode::Copy => DropExpressionUse::Read,
                        DestructuringMode::Consume => DropExpressionUse::Consume,
                    })
                    .unwrap_or(DropExpressionUse::Read);
                self.expression(initializer, usage, state)?;
                if let Some(descriptor) = self
                    .checker
                    .typed
                    .destructuring(UnitStatementId::new(self.checker.source_unit, id))
                {
                    // The typed descriptor follows layout order. Locals are declared in pattern order.
                    let mut bindings = descriptor
                        .components()
                        .iter()
                        .map(|component| {
                            let symbol = component.symbol();
                            Ok((self.checker.symbol_span(symbol)?, symbol))
                        })
                        .collect::<Result<Vec<_>, OwnershipCheckingError>>()?;
                    bindings.sort_unstable_by_key(|(span, _)| span.start());
                    for (origin, symbol) in bindings {
                        if self.checker.is_move_only_variable(symbol) {
                            self.binding_depths.insert(symbol, self.scope_depth);
                            state.insert(OwnedValue {
                                owner: None,
                                indexed_generation: None,
                                symbol,
                                origin,
                                declaration: origin,
                                scope_depth: self.scope_depth,
                            });
                            if !self.liveness.statement_after[id.index()].contains(&symbol) {
                                self.drop_named_asap(
                                    PlannerDropPoint::AfterStatement(id),
                                    symbol,
                                    state,
                                );
                            }
                        }
                    }
                }
                Ok(true)
            }
            Statement::Expression { expression } => {
                let continues = self.expression(expression, DropExpressionUse::Read, state)?;
                if continues && self.is_move_only_temporary(expression) {
                    let span = self
                        .checker
                        .parsed
                        .ast()
                        .expressions()
                        .get(expression)?
                        .span();
                    self.push_fact(PlannerDropFact::new(
                        PlannerDropPoint::AfterExpression(expression),
                        PlannerDropTarget::Temporary(expression),
                        span,
                    ));
                }
                Ok(continues)
            }
            Statement::While {
                condition, body, ..
            } => {
                self.enter_loop_span(id)?;
                let continues = self.owner_while_statement(id, condition, body, state);
                self.loop_spans.pop();
                continues
            }
            Statement::For { source, body, .. } => {
                self.enter_loop_span(id)?;
                let continues = self.iteration(id, source, body, state);
                self.loop_spans.pop();
                continues
            }
            Statement::Loop { body, .. } => {
                let mut body_state = state.clone();
                self.loop_boundaries.push(self.scope_depth);
                self.enter_loop_span(id)?;
                self.statement(body, &mut body_state)?;
                self.loop_spans.pop();
                self.loop_boundaries.pop();
                let has_exit = self
                    .checker
                    .loop_has_exit
                    .get(&id.index())
                    .copied()
                    .unwrap_or(false);
                if has_exit {
                    self.drop_loop_exit(id, state);
                }
                Ok(has_exit)
            }
        }
    }

    fn is_move_only_temporary(&self, expression: ExpressionId) -> bool {
        if self
            .checker
            .typed
            .expression_type(self.checker.unit_expression(expression))
            .and_then(|ty| self.checker.typed.types().get(ty))
            .is_some_and(|ty| {
                matches!(
                    ty,
                    UnitTypeKind::Intrinsic {
                        constructor: crate::type_checking::IntrinsicTypeConstructor::View,
                        ..
                    }
                )
            })
        {
            return false;
        }
        let unit = self.checker.unit_expression(expression);
        let Some(ty) = self.checker.typed.expression_type(unit) else {
            return false;
        };
        self.checker.borrow_result_call(expression).is_none()
            && self.checker.typed.expression_category(unit) == Some(ExpressionCategory::Temporary)
            && self.checker.typed.copyability(ty) == Copyability::MoveOnly
            && !self.is_stateless_object_type(ty)
    }

    fn is_stateless_object_type(&self, ty: crate::type_checking::UnitTypeId) -> bool {
        let Some(UnitTypeKind::Nominal { declaration, .. }) = self.checker.typed.types().get(ty)
        else {
            return false;
        };
        self.checker
            .typed
            .signatures()
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
            .is_some_and(|nominal| nominal.kind() == NominalKind::Object)
    }

    fn closure_origin(
        &self,
        expression: ExpressionId,
        state: &ValueState,
    ) -> Result<Option<ExpressionId>, OwnershipCheckingError> {
        let node = self.checker.parsed.ast().expressions().get(expression)?;
        if let Some(rhs) = self
            .checker
            .known_null_closure_rhs(expression, node.payload())?
        {
            return self.closure_origin(rhs, state);
        }
        match node.payload() {
            Expression::Lambda { .. } => Ok(Some(expression)),
            Expression::Group { expression } => self.closure_origin(*expression, state),
            Expression::Name => Ok(self
                .checker
                .reference_symbol(node.span())
                .and_then(|symbol| state.closures.get(&symbol).copied())),
            _ => Ok(None),
        }
    }

    fn drop_all(&mut self, point: PlannerDropPoint, state: &mut ValueState) {
        self.finish_borrow_forward_transport(point, state);
        state.pending_borrow_results.clear();
        self.end_borrow_bindings(point, state, |_| true);
        // callable 已退出，不能再由尚未提交的调用前缀阻止 owner 清理。
        state.pending_borrows.clear();
        state.pending_capture_borrows.clear();
        self.drop_pending_temporaries(point, state, |_| true);
        while let Some(symbol) = state.values.last().map(|value| value.symbol) {
            self.drop_named(point, symbol, state);
        }
        if let Some(receiver) = state.this.take() {
            self.push_this_fact(point, receiver);
        }
    }

    fn push_this_fact(&mut self, point: PlannerDropPoint, receiver: OwnedThis) {
        self.push_this_fact_in_iteration_scopes(point, receiver, &[]);
    }

    /// Pending receiver保留形成时所在provider集合，独立于退出动作排列。
    fn push_this_fact_in_iteration_scopes(
        &mut self,
        point: PlannerDropPoint,
        receiver: OwnedThis,
        scopes: &[UnitStatementId],
    ) {
        if let Some(receiver_type) = receiver.conditional_type {
            let fact = PlannerConditionalReceiverDropFact {
                point,
                owner: receiver.owner,
                receiver_type,
                value_origin: receiver.origin,
                preceding_drops: self
                    .facts
                    .iter()
                    .filter(|fact| fact.point() == point)
                    .count(),
            };
            if !self.conditional_receiver_facts.contains(&fact) {
                self.conditional_receiver_facts.push(fact);
                let public = fact.into_unit(self.checker.source_unit);
                self.iteration_conditional_scopes
                    .push((public, scopes.to_vec()));
                self.iteration_actions.push((
                    point,
                    crate::ownership_checking::UnitIterationCleanupAction::DropConditionalReceiver(
                        public,
                    ),
                ));
            }
        } else {
            self.push_fact(PlannerDropFact::new(
                point,
                PlannerDropTarget::This(receiver.owner),
                receiver.origin,
            ));
        }
    }

    fn drop_scope(&mut self, depth: usize, point: PlannerDropPoint, state: &mut ValueState) {
        self.end_borrow_bindings(point, state, |binding_depth| binding_depth == depth);
        self.drop_scope_values(point, state, |value_depth| value_depth == depth);
    }

    fn drop_scope_values(
        &mut self,
        point: PlannerDropPoint,
        state: &mut ValueState,
        leaves: impl Fn(usize) -> bool,
    ) {
        // Dropping a closure can also remove its captured source. Snapshot
        // symbols, not vector positions, and keep the original reverse order.
        let candidates = state
            .values
            .iter()
            .rev()
            .filter_map(|value| leaves(value.scope_depth).then_some(value.symbol))
            .collect::<Vec<_>>();
        for symbol in candidates {
            self.drop_named(point, symbol, state);
        }
    }

    fn drop_deeper_than(
        &mut self,
        depth: usize,
        loop_depth: usize,
        point: PlannerDropPoint,
        state: &mut ValueState,
    ) {
        self.end_borrow_bindings(point, state, |binding_depth| binding_depth > depth);
        state
            .pending_capture_borrows
            .retain(|borrow| borrow.loop_depth < loop_depth);
        self.drop_pending_temporaries(point, state, |pending| pending.loop_depth >= loop_depth);
        self.drop_scope_values(point, state, |value_depth| value_depth > depth);
    }

    fn drop_branch_exit(&mut self, control: ExpressionId, branch: usize, state: &mut ValueState) {
        self.drop_branch_exit_preserving(control, branch, state, None);
    }

    fn drop_branch_exit_preserving(
        &mut self,
        control: ExpressionId,
        branch: usize,
        state: &mut ValueState,
        protected: Option<UnitSymbolId>,
    ) {
        let live_after = &self.liveness.expression_after[control.index()];
        let symbols = state
            .values
            .iter()
            .filter(|value| {
                Some(value.symbol) != protected
                    && !live_after.contains(&value.symbol)
                    && !Self::waits_for_loop_exit(self.checker, self.loop_spans.last(), value)
            })
            .map(|value| value.symbol)
            .collect::<Vec<_>>();
        for symbol in symbols.into_iter().rev() {
            self.drop_named_asap(
                PlannerDropPoint::BranchExit { control, branch },
                symbol,
                state,
            );
        }
    }

    /// 在最内层循环之前声明、循环内又从未出现的值。它在循环体里始终不存活，
    /// 若在某个分支出口析构，下一轮会再析构一次；统一留给 `LoopExit` 或离开循环的转移。
    fn waits_for_loop_exit(
        checker: &Checker<'_>,
        within: Option<&crate::source::Span>,
        value: &OwnedValue,
    ) -> bool {
        within.is_some_and(|within| {
            let declared_inside = within.start() <= value.declaration.start()
                && value.declaration.end() <= within.end();
            !declared_inside
                && !checker
                    .references_by_span
                    .range((within.start(), 0)..(within.end(), 0))
                    .any(|(_, &symbol)| symbol == value.symbol)
        })
    }

    fn enter_loop_span(&mut self, id: StatementId) -> Result<(), OwnershipCheckingError> {
        let span = self.checker.parsed.ast().statements().get(id)?.span();
        self.loop_spans.push(span);
        Ok(())
    }

    fn drop_loop_exit(&mut self, statement: StatementId, state: &mut ValueState) {
        let live_after = &self.liveness.statement_after[statement.index()];
        // 内层循环的出口仍在外层循环体内，按外一层循环判断。
        let own = self
            .checker
            .parsed
            .ast()
            .statements()
            .get(statement)
            .ok()
            .map(|node| node.span());
        let enclosing = self
            .loop_spans
            .iter()
            .rev()
            .find(|span| Some(**span) != own);
        let symbols = state
            .values
            .iter()
            .filter(|value| {
                !live_after.contains(&value.symbol)
                    && !Self::waits_for_loop_exit(self.checker, enclosing, value)
            })
            .map(|value| value.symbol)
            .collect::<Vec<_>>();
        for symbol in symbols.into_iter().rev() {
            self.drop_named_asap(PlannerDropPoint::LoopExit(statement), symbol, state);
        }
    }

    fn live_after(&self, point: PlannerDropPoint) -> &std::collections::BTreeSet<UnitSymbolId> {
        match point {
            PlannerDropPoint::BranchEntry { control, branch } => self
                .liveness
                .if_branch_live_in
                .get(&control.index())
                .and_then(|arms| arms.get(branch))
                .or_else(|| {
                    self.liveness
                        .when_entry_live_in
                        .get(&(control.index(), branch))
                })
                .unwrap_or(&self.liveness.expression_after[control.index()]),
            PlannerDropPoint::AfterExpression(expression)
            | PlannerDropPoint::AfterBinaryOperands(expression)
            | PlannerDropPoint::CallReturn(expression)
            | PlannerDropPoint::ControlTransfer(expression)
            | PlannerDropPoint::BeforeReplacement(expression)
            | PlannerDropPoint::AfterReplacement(expression)
            | PlannerDropPoint::BranchExit {
                control: expression,
                ..
            }
            | PlannerDropPoint::WhenComparisonCompleted {
                control: expression,
                ..
            }
            | PlannerDropPoint::WhenAlternativeNoMatch {
                control: expression,
                ..
            }
            | PlannerDropPoint::WhenAlternativeMatch {
                control: expression,
                ..
            } => &self.liveness.expression_after[expression.index()],
            PlannerDropPoint::AfterStatement(statement) | PlannerDropPoint::LoopExit(statement) => {
                &self.liveness.statement_after[statement.index()]
            }
            PlannerDropPoint::FunctionEntry(item) => &self.liveness.function_live_in[&item.index()],
            PlannerDropPoint::LambdaEntry(expression) => {
                &self.liveness.lambda_live_in[&expression.index()]
            }
        }
    }
}

pub(in crate::ownership_checking::compilation_unit::dataflow) mod conditional_custody;
