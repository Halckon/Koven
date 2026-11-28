//! Sealed, read-only original facts shared by Unit planning and body emission.
//! A query provider is not source identity, a plan, or permission to publish a Program.
use super::*;
use crate::type_checking::{
    UnitCallableTarget, UnitExpressionId, UnitStatementId, ValidatedCompilationUnitTypes,
};

/// Frontend-issued facts only. No raw ownership, conversion or callback escape.
/// ```compile_fail,E0277
/// use lang_frontend::ownership_checking::UnitLoweringFacts;
/// struct Forged;
/// impl UnitLoweringFacts for Forged {}
/// ```
/// Query access cannot be converted back into ordinary ownership authority.
/// ```compile_fail,E0599
/// use lang_frontend::ownership_checking::{CompilationUnitOwnership, UnitLoweringFacts};
/// fn escape(facts: &dyn UnitLoweringFacts) -> &CompilationUnitOwnership {
///     facts.ownership()
/// }
/// ```
pub trait UnitLoweringFacts: UnitPreflightFacts + std::fmt::Debug {
    #[doc(hidden)]
    fn alternative_owned_terminal(
        &self,
        _scope: UnitStatementId,
    ) -> Option<&[super::AlternativeOwnedTerminalPlan; 2]> {
        None
    }

    /// Exclusive checked shared rotation. A matching caller must use its own
    /// named Refine declaration and may not fall back to generic lowering.
    fn shared_rotation(
        &self,
        _typed: &crate::type_checking::CompilationUnitTypes,
        _declaration: crate::name_resolution::DeclarationId,
        _item: crate::type_checking::UnitItemId,
    ) -> Option<super::UnitRotationDeclaration> {
        None
    }

    /// True only at an exclusive named rotation whose flat loop/drop rows
    /// were partitioned. Generic Refine and Compatibility must refuse it.
    fn requires_shared_rotation(&self, _item: crate::type_checking::UnitItemId) -> bool {
        false
    }

    /// Mandatory named route for a checked direct single-holder replacement.
    fn direct_shared(
        &self,
        _typed: &crate::type_checking::CompilationUnitTypes,
        _owner: crate::name_resolution::DeclarationId,
        _item: crate::type_checking::UnitItemId,
    ) -> Option<&super::UnitDirectSharedDeclaration> {
        None
    }

    /// Exact scoped body awaiting mandatory named lowering.
    #[doc(hidden)]

    fn scoped_nested_callable(
        &self,
        _item: crate::type_checking::UnitItemId,
    ) -> Option<&super::ScopedNestedCallableReceipt> {
        None
    }

    /// Exact conditional Break payload for a named body, not flat facts.
    #[doc(hidden)]
    fn conditional_break(
        &self,
        _typed: &crate::type_checking::CompilationUnitTypes,
        _item: crate::type_checking::UnitItemId,
    ) -> Option<super::ConditionalBreakInputs<'_>> {
        None
    }

    /// Mandatory checked local nullable loop body carried by this Unit.
    #[doc(hidden)]
    fn nullable_owned_loop(
        &self,
        _typed: &crate::type_checking::CompilationUnitTypes,
        _item: crate::type_checking::UnitItemId,
    ) -> Option<&super::SealedNullableLoop> {
        None
    }

    /// Flat facts do not authorize a named body with a partitioned scope.
    fn requires_named_owned_body(&self, item: crate::type_checking::UnitItemId) -> bool {
        self.requires_shared_rotation(item)
    }

    /// Exact finite-loop authorization for the qualified owning function.
    ///
    /// A selected loop has a role-specific cleanup plan. Flat iteration and
    /// cleanup queries intentionally omit its partitioned rows. Their absence
    /// is not an empty cleanup plan or permission to use a generic lowering
    /// route. A consumer must match and consume the qualified selected plan
    /// through the dedicated route, or reject the function.
    fn selected_owned_function(
        &self,
        _function: crate::type_checking::UnitItemId,
    ) -> Option<&UnitSelectedOwnedLoop> {
        None
    }

    #[doc(hidden)]
    fn selected_owned_loop(&self, _provider: UnitStatementId) -> Option<&UnitSelectedOwnedLoop> {
        None
    }

    /// Exact mixed wrapper across a first-trip Break in this qualified scope.
    fn mixed_owned_break(&self, _scope: UnitStatementId) -> Option<&UnitMixedOwnedBreak> {
        None
    }

    /// Exact mixed callable wrapper and its qualified owner boundaries.
    fn mixed_owned_wrapper(&self, _scope: UnitStatementId) -> Option<&UnitMixedOwnedWrapper> {
        None
    }

    /// Exact comma-when terminal ownership for this complete source-qualified scope.

    fn comma_when_cleanup(&self, _scope: UnitStatementId) -> Option<&super::UnitCommaWhenCleanup> {
        None
    }

    /// Guarded borrow-or-move of a single concrete prior callable.
    fn previous_pick_cleanup(&self, _scope: UnitStatementId) -> Option<&UnitPreviousPickCleanup> {
        None
    }

    /// Branch-specialized borrow-or-move of one of two concrete prior callables.
    fn previous_choice_cleanup(
        &self,
        _scope: UnitStatementId,
    ) -> Option<&UnitPreviousChoiceCleanup> {
        None
    }

    /// Indexed declaration lookup for the verified borrowing wrapper.
    fn previous_choice_wrapper(
        &self,
        _wrapper: UnitExpressionId,
    ) -> Option<&UnitPreviousChoiceCleanup> {
        None
    }

    /// Exact owned-capture alias without a merged physical environment.
    fn owned_conditional_alias_cleanup(
        &self,
        _scope: UnitStatementId,
    ) -> Option<&UnitOwnedConditionalAliasCleanup> {
        None
    }

    /// Exact common backing release, without authority to merge concrete closures.
    fn common_backing_cleanup(&self, _scope: UnitStatementId) -> Option<&UnitCommonBackingCleanup> {
        None
    }

    /// Exact branched replacement acquisition and cleanup.
    fn replacement_choice_cleanup(
        &self,
        _scope: UnitStatementId,
    ) -> Option<&UnitReplacementChoiceCleanup> {
        None
    }

    /// Exact nested callable selection and its branch-local continuation.
    fn nested_callable_cleanup(
        &self,
        _scope: UnitStatementId,
    ) -> Option<&UnitNestedCallableCleanup> {
        None
    }

    /// Sealed scope of an immutable conditional formation followed by an alias and call.
    fn conditional_alias_cleanup(
        &self,
        _scope: UnitStatementId,
    ) -> Option<&UnitConditionalAliasCleanup> {
        None
    }

    /// Lookup the same sealed proof by its exact borrowed call, for instance planning.
    fn conditional_alias_view(
        &self,
        _call: UnitExpressionId,
    ) -> Option<&UnitConditionalAliasCleanup> {
        None
    }

    /// Scoped borrowed conditional callback retirement in a direct declaration call.
    fn callback_cleanup(&self, _call: UnitExpressionId) -> Option<&UnitCallbackCleanup> {
        None
    }

    /// Scoped named-callee cleanup on both actual argument exits of ordinary Unit.
    fn named_callable_cleanup(&self, _call: UnitExpressionId) -> Option<&UnitNamedCallableCleanup> {
        None
    }

    /// Scoped physical call cleanup from the successful ordinary Unit only.
    fn computed_callee_cleanup(
        &self,
        _call: UnitExpressionId,
    ) -> Option<&UnitComputedCalleeCleanup> {
        None
    }

    /// Inputs to layout preflight from a complete guarded teardown; not routing authority.
    fn guarded_capture_layout(
        &self,
        _wrapper: UnitExpressionId,
    ) -> Option<&UnitGuardedCaptureLayout> {
        None
    }

    /// Read-only bounded original-run linkage, not ownership or admission authority.
    /// Experimental/other providers remain unsupported unless explicitly implemented.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_literal_call_link(
        &self,
        _call: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Original branch-path acquisition provenance, independently scoped from literal calls.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_branch_link(
        &self,
        _split: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Original live-forward acquisition and callable provenance; no admission authority.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_forward_link(
        &self,
        _call: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Original independently sealed bounded-counter arm acquisition producer.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_arm_counter_link(
        &self,
        _branch: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Original independently sealed conditional counter-exit arm acquisitions.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_arm_counter_break_link(
        &self,
        _branch: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Original counter-break arms and optional source suffix share one ordinal set.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_arm_counter_break_suffix_link(
        &self,
        _branch: UnitExpressionId,
        _suffix: Option<(UnitExpressionId, UnitExpressionId)>,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Joint original surrounding acquisitions; occurrences cannot share an ordinal.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_arm_break_surrounding_link(
        &self,
        _branch: UnitExpressionId,
        _calls: &[(UnitExpressionId, UnitExpressionId)],
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Original tail-break source suffix acquisition, disjoint from both arm call chains.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_arm_break_suffix_link(
        &self,
        _branch: UnitExpressionId,
        _call: UnitExpressionId,
        _argument: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Original independently sealed tail-break arm-pair acquisitions and callable producer.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_arm_break_link(
        &self,
        _branch: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Original ordinary arm-pair acquisitions and their real callable producer.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_arm_loop_link(
        &self,
        _branch: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Original single external source-prefix acquisition, disjoint from both arm call chains.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_arm_loop_prefix_link(
        &self,
        _branch: UnitExpressionId,
        _call: UnitExpressionId,
        _argument: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Original core no-carry acquisition provenance, without a catalog coverage upgrade.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_fresh_loop_link(
        &self,
        _statement: crate::type_checking::UnitStatementId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Original Partial loop acquisition provenance; never a completeness authority.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_loop_link(
        &self,
        _statement: crate::type_checking::UnitStatementId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Auxiliary-binding full-fact provenance; not admission authority.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_aux_binding_link(
        &self,
        _call: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Distinct-root auxiliary full-fact provenance, not admission authority.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_distinct_aux_binding_link(
        &self,
        _call: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Later-use auxiliary full-fact provenance, not admission authority.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_later_aux_binding_link(
        &self,
        _call: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Bounded interleaved auxiliary provenance, not admission authority.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_interleaved_aux_link(
        &self,
        _call: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Complete binding-region acquisition provenance, not admission authority.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_binding_link(
        &self,
        _call: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        Err(d10_catalog_experiment::CallableLoanLinkError::Unsupported)
    }
    /// Actual acquisition provenance only; not binding-lifetime closure.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_entry_borrow_link(
        &self,
        _call: UnitExpressionId,
    ) -> Option<crate::type_checking::UnitItemId> {
        None
    }
    /// Original is_compatible_with query.
    fn is_compatible_with(&self, typed: &ValidatedCompilationUnitTypes) -> bool;
    /// Original loan_action_observations query.
    fn loan_action_observations(&self) -> &[UnitLoanActionObservation];
    /// Original map_iteration query.
    fn map_iteration(&self, statement: UnitStatementId) -> Option<&UnitMapIterationOwnershipPlan>;
    /// Original iteration_cleanup_at query.
    fn iteration_cleanup_at(&self, point: UnitDropPoint) -> Option<&[UnitIterationCleanupAction]>;
    /// Ordinary sequential/numeric provider rows in original publication order.
    /// Narrow handoffs continue to supply only their existing point queries.
    fn ordinary_iterations(&self) -> Option<&[UnitIterationOwnershipPlan]> {
        None
    }
    /// Original iteration query.
    fn iteration(&self, statement: UnitStatementId) -> Option<&UnitIterationOwnershipPlan>;
    /// Original bindings query.
    fn bindings(&self) -> &[UnitOwnershipBindingDescriptor];
    /// Original borrow binding transports query.
    fn borrow_binding_transports(&self) -> &[UnitBorrowBindingTransportFact];
    /// Original borrow call handoffs query.
    fn borrow_call_handoffs(&self) -> &[UnitBorrowCallHandoffFact];
    /// Bounded pre-dispatch retirement; not a normal CallReturn or general CFG permission.
    fn return_borrow_retirements_at(
        &self,
        _producer: UnitExpressionId,
    ) -> &[ReturnBorrowRetirement] {
        &[]
    }
    /// Original call argument completed query.
    fn call_argument_completed(&self, expression: UnitExpressionId) -> bool;
    /// Original call may dispatch query.
    fn call_may_dispatch(&self, call: UnitExpressionId) -> Option<bool>;
    /// Original call site was entered query.
    fn call_site_was_entered(&self, expression: UnitExpressionId) -> bool;
    /// Actual operand evaluation facts, including the first definite exit.
    fn interpolation_evaluations(&self) -> &[UnitInterpolationEvaluation] {
        &[]
    }
    /// Original callable origin query.
    fn callable_origin(&self, expression: UnitExpressionId) -> Option<UnitCallableOriginFact>;
    /// Original captures query.
    fn captures(&self) -> &[UnitClosureCaptureDescriptor];
    /// Original closure query.
    fn closure(&self, expression: UnitExpressionId) -> Option<UnitClosureDescriptor>;
    /// Original closure callable return query.
    fn closure_callable_return(
        &self,
        target: UnitCallableTarget,
    ) -> Option<&UnitClosureCallableReturnSummary>;
    /// Original conditional receiver deliveries query.
    fn conditional_receiver_deliveries(&self) -> &[UnitConditionalReceiverDeliveryFact];
    /// Original conditional receiver delivery query.
    fn conditional_receiver_delivery(
        &self,
        call: UnitExpressionId,
    ) -> Option<UnitConditionalReceiverDeliveryFact>;
    /// Original conditional receiver drops query.
    fn conditional_receiver_drops(&self) -> &[UnitConditionalReceiverDropFact];
    /// Original construction plans query.
    fn construction_plans(&self) -> &[UnitConstructionOwnershipPlan];
    /// Original deferred query.
    fn deferred(&self) -> &[UnitOwnershipDeferredFact];
    /// Original delegations query.
    fn delegations(&self) -> &[UnitDelegationOwnershipPlan];
    /// Original direct call loan ends query.
    fn direct_call_loan_ends(&self) -> &[UnitDirectCallLoanEndFact];
    /// Actual unwind endings for shared arguments holding an owned class result.
    fn class_result_argument_unwinds(&self) -> &[UnitDirectCallLoanEndFact] {
        &[]
    }
    /// Actual unwind endings for shared owned temporaries of named singleton calls.
    fn singleton_temporary_argument_unwinds(&self) -> &[UnitDirectCallLoanEndFact] {
        &[]
    }
    /// Original drops query.
    fn drops(&self) -> &[UnitDropFact];
    /// Original field replacement query.
    fn field_replacement(
        &self,
        expression: UnitExpressionId,
    ) -> Option<&super::UnitFieldReplaceOwnershipPlan>;
    /// Original lambda was entered query.
    fn lambda_was_entered(&self, expression: UnitExpressionId) -> bool;
    /// Original non null assertion query.
    fn non_null_assertion(
        &self,
        expression: UnitExpressionId,
    ) -> Option<&UnitNonNullAssertionOwnershipPlan>;
    /// Original nullable when use query.
    fn nullable_when_use(&self, argument: UnitExpressionId) -> Option<&UnitNullableWhenUseFact>;
    /// Original owner observations query.
    fn owner_observations(&self) -> &[UnitOwnerObservation];
    /// Original ownership primitive query.
    fn ownership_primitive(
        &self,
        expression: UnitExpressionId,
    ) -> Option<&super::UnitOwnershipPrimitiveOwnershipPlan>;
    /// Original pointer callable return query.
    fn pointer_callable_return(
        &self,
        target: UnitCallableTarget,
    ) -> Option<&UnitPointerCallableReturnSummary>;
    /// Original rc effects query.
    fn rc_effects(&self) -> &[UnitRcOwnershipEffect];
    /// Exact planner-observed call prefix receiver ends, before call dispatch.
    #[doc(hidden)]
    fn receiver_call_prefix_ends(&self) -> &[UnitReceiverCallPrefixEndFact] {
        &[]
    }
    /// Same-call borrow transports from actual normal pending retirement.
    #[doc(hidden)]
    fn normal_member_borrow_transports(&self) -> &[UnitBorrowCallTransportFact] {
        &[]
    }
    /// Original receiver call return ends query.
    fn receiver_call_return_ends(&self) -> &[UnitReceiverCallReturnEndFact];
    /// Original receiver fact query.
    fn receiver_fact(&self, call: UnitExpressionId) -> Option<&UnitReceiverOwnershipFact>;
    /// Original receiver facts query.
    fn receiver_facts(&self) -> &[UnitReceiverOwnershipFact];
    /// Original string effect query.
    fn string_effect(&self, expression: UnitExpressionId) -> Option<UnitStringOwnershipEffect>;
    /// Original value deliveries query.
    fn value_deliveries(&self) -> &[UnitValueDeliveryFact];
}

impl UnitLoweringFacts for CompilationUnitOwnership {
    fn alternative_owned_terminal(
        &self,
        scope: UnitStatementId,
    ) -> Option<&[super::AlternativeOwnedTerminalPlan; 2]> {
        self.alternative_terminals.get(&scope).map(Box::as_ref)
    }

    fn shared_rotation(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        declaration: crate::name_resolution::DeclarationId,
        item: crate::type_checking::UnitItemId,
    ) -> Option<super::UnitRotationDeclaration> {
        self.published_shared_rotation(typed, declaration, item)
    }

    fn direct_shared(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        owner: crate::name_resolution::DeclarationId,
        item: crate::type_checking::UnitItemId,
    ) -> Option<&super::UnitDirectSharedDeclaration> {
        self.named_direct(typed, owner, item)
    }

    fn scoped_nested_callable(
        &self,
        item: crate::type_checking::UnitItemId,
    ) -> Option<&super::ScopedNestedCallableReceipt> {
        self.scoped_nested
            .as_deref()
            .filter(|receipt| receipt.item() == item)
    }

    fn conditional_break(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        item: crate::type_checking::UnitItemId,
    ) -> Option<super::ConditionalBreakInputs<'_>> {
        self.conditional_break.as_ref()?.inputs(self, typed, item)
    }

    fn nullable_owned_loop(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        item: crate::type_checking::UnitItemId,
    ) -> Option<&super::SealedNullableLoop> {
        self.matches_raw_types(typed).then_some(())?;
        self.nullable_owned_loop
            .as_ref()
            .filter(|plan| plan.site().item == item)
    }

    fn requires_named_owned_body(&self, item: crate::type_checking::UnitItemId) -> bool {
        if self.scoped_nested_callable(item).is_some()
            || self
                .nullable_owned_loop
                .as_ref()
                .is_some_and(|plan| plan.site().item == item)
        {
            return true;
        }
        if self
            .conditional_break
            .as_ref()
            .is_some_and(|plan| plan.item() == item)
        {
            return true;
        }
        self.has_published_shared_rotation(item) || self.has_named_direct(item)
    }

    fn requires_shared_rotation(&self, item: crate::type_checking::UnitItemId) -> bool {
        self.has_published_shared_rotation(item)
    }

    fn selected_owned_function(
        &self,
        function: crate::type_checking::UnitItemId,
    ) -> Option<&UnitSelectedOwnedLoop> {
        if self.selected_owned_loops.len() != 1 {
            return None;
        }
        self.selected_owned_loops
            .values()
            .next()
            .filter(|plan| plan.function() == function)
    }

    fn selected_owned_loop(&self, provider: UnitStatementId) -> Option<&UnitSelectedOwnedLoop> {
        self.selected_owned_loops.get(&provider)
    }

    fn mixed_owned_break(&self, scope: UnitStatementId) -> Option<&UnitMixedOwnedBreak> {
        self.mixed_owned_breaks.get(&scope)
    }

    fn mixed_owned_wrapper(&self, scope: UnitStatementId) -> Option<&UnitMixedOwnedWrapper> {
        self.mixed_owned_wrappers.get(&scope)
    }

    fn comma_when_cleanup(&self, scope: UnitStatementId) -> Option<&super::UnitCommaWhenCleanup> {
        self.comma_when.get(&scope)
    }

    fn conditional_alias_view(
        &self,
        call: UnitExpressionId,
    ) -> Option<&UnitConditionalAliasCleanup> {
        self.conditional_alias_cleanups
            .get(self.conditional_alias_views.get(&call)?)
    }

    fn previous_pick_cleanup(&self, scope: UnitStatementId) -> Option<&UnitPreviousPickCleanup> {
        self.previous_pick_cleanups
            .get(&scope)
            .filter(|cleanup| cleanup.choice().is_none())
    }

    fn previous_choice_cleanup(
        &self,
        scope: UnitStatementId,
    ) -> Option<&UnitPreviousChoiceCleanup> {
        self.previous_pick_cleanups.get(&scope)?.choice()
    }

    fn previous_choice_wrapper(
        &self,
        wrapper: UnitExpressionId,
    ) -> Option<&UnitPreviousChoiceCleanup> {
        self.previous_choice_cleanup(*self.previous_choice_wrappers.get(&wrapper)?)
    }

    fn owned_conditional_alias_cleanup(
        &self,
        scope: UnitStatementId,
    ) -> Option<&UnitOwnedConditionalAliasCleanup> {
        self.owned_conditional_alias_cleanups.get(&scope)
    }

    fn common_backing_cleanup(&self, scope: UnitStatementId) -> Option<&UnitCommonBackingCleanup> {
        self.common_backing_cleanups.get(&scope)
    }

    fn replacement_choice_cleanup(
        &self,
        scope: UnitStatementId,
    ) -> Option<&UnitReplacementChoiceCleanup> {
        self.replacement_choice_cleanups.get(&scope)
    }

    fn nested_callable_cleanup(
        &self,
        scope: UnitStatementId,
    ) -> Option<&UnitNestedCallableCleanup> {
        self.nested_callable_cleanups.get(&scope)
    }

    fn conditional_alias_cleanup(
        &self,
        scope: UnitStatementId,
    ) -> Option<&UnitConditionalAliasCleanup> {
        self.conditional_alias_cleanups.get(&scope)
    }

    fn callback_cleanup(&self, call: UnitExpressionId) -> Option<&UnitCallbackCleanup> {
        self.callback_cleanups.get(&call)
    }

    fn named_callable_cleanup(&self, call: UnitExpressionId) -> Option<&UnitNamedCallableCleanup> {
        self.named_callable_cleanups.get(&call)
    }

    fn computed_callee_cleanup(
        &self,
        call: UnitExpressionId,
    ) -> Option<&UnitComputedCalleeCleanup> {
        self.computed_callee_cleanups.get(&call)
    }

    fn guarded_capture_layout(
        &self,
        wrapper: UnitExpressionId,
    ) -> Option<&UnitGuardedCaptureLayout> {
        self.guarded_capture_layouts.get(&wrapper)
    }

    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_arm_loop_prefix_link(
        &self,
        branch: UnitExpressionId,
        call: UnitExpressionId,
        argument: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_arm_loop_prefix_link(self, branch, call, argument)
    }

    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_arm_counter_link(
        &self,
        branch: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_arm_counter_link(self, branch)
    }
    /// Original independently sealed conditional counter-exit arm acquisitions.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_arm_counter_break_link(
        &self,
        branch: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_arm_counter_break_link(self, branch)
    }

    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_arm_counter_break_suffix_link(
        &self,
        branch: UnitExpressionId,
        suffix: Option<(UnitExpressionId, UnitExpressionId)>,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_arm_counter_break_suffix_link(self, branch, suffix)
    }

    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_arm_break_surrounding_link(
        &self,
        branch: UnitExpressionId,
        calls: &[(UnitExpressionId, UnitExpressionId)],
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_arm_break_surrounding_link(self, branch, calls)
    }

    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_arm_break_suffix_link(
        &self,
        branch: UnitExpressionId,
        call: UnitExpressionId,
        argument: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_arm_break_suffix_link(self, branch, call, argument)
    }

    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_arm_break_link(
        &self,
        branch: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_arm_break_link(self, branch)
    }

    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_arm_loop_link(
        &self,
        branch: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_arm_loop_link(self, branch)
    }

    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_fresh_loop_link(
        &self,
        statement: crate::type_checking::UnitStatementId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_fresh_loop_link(self, statement)
    }

    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_aux_binding_link(
        &self,
        call: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_aux_binding_link(self, call)
    }
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_distinct_aux_binding_link(
        &self,
        call: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_distinct_aux_binding_link(self, call)
    }
    /// Later-use auxiliary full-fact provenance, not admission authority.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_later_aux_binding_link(
        &self,
        call: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_later_aux_binding_link(self, call)
    }
    /// Bounded interleaved auxiliary provenance, not admission authority.
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_interleaved_aux_link(
        &self,
        call: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_interleaved_aux_link(self, call)
    }

    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_loop_link(
        &self,
        statement: crate::type_checking::UnitStatementId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_loop_link(self, statement)
    }

    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_binding_link(
        &self,
        call: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_binding_link(self, call)
    }
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_forward_link(
        &self,
        call: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_forward_link(self, call)
    }
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_literal_call_link(
        &self,
        call: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_literal_call_link(self, call)
    }
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_branch_link(
        &self,
        split: UnitExpressionId,
    ) -> Result<crate::type_checking::UnitItemId, d10_catalog_experiment::CallableLoanLinkError>
    {
        CompilationUnitOwnership::d10_branch_link(self, split)
    }
    #[cfg(feature = "d10-catalog-experiment")]
    fn d10_entry_borrow_link(
        &self,
        call: UnitExpressionId,
    ) -> Option<crate::type_checking::UnitItemId> {
        CompilationUnitOwnership::d10_entry_borrow_link(self, call)
    }
    fn is_compatible_with(&self, typed: &ValidatedCompilationUnitTypes) -> bool {
        CompilationUnitOwnership::is_compatible_with(self, typed)
    }

    fn loan_action_observations(&self) -> &[UnitLoanActionObservation] {
        CompilationUnitOwnership::loan_action_observations(self)
    }

    fn map_iteration(&self, statement: UnitStatementId) -> Option<&UnitMapIterationOwnershipPlan> {
        CompilationUnitOwnership::map_iteration(self, statement)
    }

    fn iteration_cleanup_at(&self, point: UnitDropPoint) -> Option<&[UnitIterationCleanupAction]> {
        CompilationUnitOwnership::iteration_cleanup_at(self, point)
    }

    fn ordinary_iterations(&self) -> Option<&[UnitIterationOwnershipPlan]> {
        Some(self.iterations())
    }

    fn iteration(&self, statement: UnitStatementId) -> Option<&UnitIterationOwnershipPlan> {
        CompilationUnitOwnership::iteration(self, statement)
    }

    fn bindings(&self) -> &[UnitOwnershipBindingDescriptor] {
        CompilationUnitOwnership::bindings(self)
    }
    fn borrow_binding_transports(&self) -> &[UnitBorrowBindingTransportFact] {
        CompilationUnitOwnership::borrow_binding_transports(self)
    }
    fn borrow_call_handoffs(&self) -> &[UnitBorrowCallHandoffFact] {
        CompilationUnitOwnership::borrow_call_handoffs(self)
    }
    fn return_borrow_retirements_at(
        &self,
        producer: UnitExpressionId,
    ) -> &[ReturnBorrowRetirement] {
        CompilationUnitOwnership::return_borrow_retirements_at(self, producer)
    }
    fn call_argument_completed(&self, expression: UnitExpressionId) -> bool {
        CompilationUnitOwnership::call_argument_completed(self, expression)
    }
    fn call_may_dispatch(&self, call: UnitExpressionId) -> Option<bool> {
        CompilationUnitOwnership::call_may_dispatch(self, call)
    }
    fn call_site_was_entered(&self, expression: UnitExpressionId) -> bool {
        CompilationUnitOwnership::call_site_was_entered(self, expression)
    }
    fn interpolation_evaluations(&self) -> &[UnitInterpolationEvaluation] {
        CompilationUnitOwnership::interpolation_evaluations(self)
    }
    fn callable_origin(&self, expression: UnitExpressionId) -> Option<UnitCallableOriginFact> {
        CompilationUnitOwnership::callable_origin(self, expression)
    }
    fn captures(&self) -> &[UnitClosureCaptureDescriptor] {
        CompilationUnitOwnership::captures(self)
    }
    fn closure(&self, expression: UnitExpressionId) -> Option<UnitClosureDescriptor> {
        CompilationUnitOwnership::closure(self, expression)
    }
    fn closure_callable_return(
        &self,
        target: UnitCallableTarget,
    ) -> Option<&UnitClosureCallableReturnSummary> {
        CompilationUnitOwnership::closure_callable_return(self, target)
    }
    fn conditional_receiver_deliveries(&self) -> &[UnitConditionalReceiverDeliveryFact] {
        CompilationUnitOwnership::conditional_receiver_deliveries(self)
    }
    fn conditional_receiver_delivery(
        &self,
        call: UnitExpressionId,
    ) -> Option<UnitConditionalReceiverDeliveryFact> {
        CompilationUnitOwnership::conditional_receiver_delivery(self, call)
    }
    fn conditional_receiver_drops(&self) -> &[UnitConditionalReceiverDropFact] {
        CompilationUnitOwnership::conditional_receiver_drops(self)
    }
    fn construction_plans(&self) -> &[UnitConstructionOwnershipPlan] {
        CompilationUnitOwnership::construction_plans(self)
    }
    fn deferred(&self) -> &[UnitOwnershipDeferredFact] {
        CompilationUnitOwnership::deferred(self)
    }
    fn delegations(&self) -> &[UnitDelegationOwnershipPlan] {
        CompilationUnitOwnership::delegations(self)
    }
    fn direct_call_loan_ends(&self) -> &[UnitDirectCallLoanEndFact] {
        CompilationUnitOwnership::direct_call_loan_ends(self)
    }
    fn class_result_argument_unwinds(&self) -> &[UnitDirectCallLoanEndFact] {
        CompilationUnitOwnership::class_result_argument_unwinds(self)
    }
    fn singleton_temporary_argument_unwinds(&self) -> &[UnitDirectCallLoanEndFact] {
        CompilationUnitOwnership::singleton_temporary_argument_unwinds(self)
    }
    fn drops(&self) -> &[UnitDropFact] {
        CompilationUnitOwnership::drops(self)
    }
    fn field_replacement(
        &self,
        expression: UnitExpressionId,
    ) -> Option<&super::UnitFieldReplaceOwnershipPlan> {
        CompilationUnitOwnership::field_replacement(self, expression)
    }
    fn lambda_was_entered(&self, expression: UnitExpressionId) -> bool {
        CompilationUnitOwnership::lambda_was_entered(self, expression)
    }
    fn non_null_assertion(
        &self,
        expression: UnitExpressionId,
    ) -> Option<&UnitNonNullAssertionOwnershipPlan> {
        CompilationUnitOwnership::non_null_assertion(self, expression)
    }
    fn nullable_when_use(&self, argument: UnitExpressionId) -> Option<&UnitNullableWhenUseFact> {
        CompilationUnitOwnership::nullable_when_use(self, argument)
    }
    fn owner_observations(&self) -> &[UnitOwnerObservation] {
        CompilationUnitOwnership::owner_observations(self)
    }
    fn ownership_primitive(
        &self,
        expression: UnitExpressionId,
    ) -> Option<&super::UnitOwnershipPrimitiveOwnershipPlan> {
        CompilationUnitOwnership::ownership_primitive(self, expression)
    }
    fn pointer_callable_return(
        &self,
        target: UnitCallableTarget,
    ) -> Option<&UnitPointerCallableReturnSummary> {
        CompilationUnitOwnership::pointer_callable_return(self, target)
    }
    fn rc_effects(&self) -> &[UnitRcOwnershipEffect] {
        CompilationUnitOwnership::rc_effects(self)
    }
    fn receiver_call_prefix_ends(&self) -> &[UnitReceiverCallPrefixEndFact] {
        CompilationUnitOwnership::receiver_call_prefix_ends(self)
    }
    fn normal_member_borrow_transports(&self) -> &[UnitBorrowCallTransportFact] {
        CompilationUnitOwnership::borrow_call_transports(self)
    }
    fn receiver_call_return_ends(&self) -> &[UnitReceiverCallReturnEndFact] {
        CompilationUnitOwnership::receiver_call_return_ends(self)
    }
    fn receiver_fact(&self, call: UnitExpressionId) -> Option<&UnitReceiverOwnershipFact> {
        CompilationUnitOwnership::receiver_fact(self, call)
    }
    fn receiver_facts(&self) -> &[UnitReceiverOwnershipFact] {
        CompilationUnitOwnership::receiver_facts(self)
    }
    fn string_effect(&self, expression: UnitExpressionId) -> Option<UnitStringOwnershipEffect> {
        CompilationUnitOwnership::string_effect(self, expression)
    }
    fn value_deliveries(&self) -> &[UnitValueDeliveryFact] {
        CompilationUnitOwnership::value_deliveries(self)
    }
}

mod queries;
