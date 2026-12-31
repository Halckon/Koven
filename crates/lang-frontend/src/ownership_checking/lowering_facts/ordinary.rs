//! Forward validated ordinary Unit ownership facts to the sealed lowering interface.
use super::*;
use crate::name_resolution::UnitSymbolId;

impl UnitLoweringFacts for CompilationUnitOwnership {
    fn vpl01(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        call: UnitExpressionId,
    ) -> Option<&UnitVpl01Receipt> {
        self.matches_raw_types(typed).then_some(())?;
        if self.has_constant_control_facts()
            || !self.diagnostics().is_empty()
            || !self.deferred().is_empty()
        {
            return None;
        }
        self.vpl01.get(&call)?.as_ref()
    }

    fn vpl01_in_function(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        function: crate::type_checking::UnitItemId,
    ) -> Option<&UnitVpl01Receipt> {
        let call = self.vpl01_by_function.get(&function).copied().flatten()?;
        self.vpl01(typed, call)
            .filter(|proof| proof.function() == function)
    }

    fn box_shared_argument(&self, call: UnitExpressionId) -> Option<&UnitBoxSharedArgumentFact> {
        self.published_box_shared_argument(call)
    }

    fn indexed_lexical_borrow(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        item: crate::type_checking::UnitItemId,
    ) -> Option<&UnitIndexedLexicalBorrow> {
        self.matches_raw_types(typed).then_some(())?;
        if !self.diagnostics().is_empty() || !self.deferred().is_empty() {
            return None;
        }
        self.indexed_lexical_borrows.get(&item)
    }
    fn indexed_copy_field_owner(
        &self,
        member: UnitExpressionId,
    ) -> Option<crate::name_resolution::UnitSymbolId> {
        CompilationUnitOwnership::indexed_copy_field_owner(self, member)
    }

    fn nested_range_binding(
        &self,
        binding: crate::name_resolution::UnitSymbolId,
    ) -> Option<&NestedRangeBinding> {
        self.nested_ranges.get(&binding)
    }

    fn alternative_owned_terminal(
        &self,
        scope: UnitStatementId,
    ) -> Option<&[super::super::AlternativeOwnedTerminalPlan; 2]> {
        self.alternative_terminals.get(&scope).map(Box::as_ref)
    }

    fn shared_rotation(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        declaration: crate::name_resolution::DeclarationId,
        item: crate::type_checking::UnitItemId,
    ) -> Option<super::super::UnitRotationDeclaration> {
        self.published_shared_rotation(typed, declaration, item)
    }

    fn direct_shared(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        owner: crate::name_resolution::DeclarationId,
        item: crate::type_checking::UnitItemId,
    ) -> Option<&super::super::UnitDirectSharedDeclaration> {
        self.named_direct(typed, owner, item)
    }

    fn scoped_nested_callable(
        &self,
        item: crate::type_checking::UnitItemId,
    ) -> Option<&super::super::ScopedNestedCallableReceipt> {
        self.scoped_nested
            .as_deref()
            .filter(|receipt| receipt.item() == item)
    }

    fn conditional_break(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        item: crate::type_checking::UnitItemId,
    ) -> Option<super::super::ConditionalBreakInputs<'_>> {
        self.conditional_break.as_ref()?.inputs(self, typed, item)
    }

    fn nullable_owned_loop(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        item: crate::type_checking::UnitItemId,
    ) -> Option<&super::super::SealedNullableLoop> {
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

    fn comma_when_cleanup(
        &self,
        scope: UnitStatementId,
    ) -> Option<&super::super::UnitCommaWhenCleanup> {
        self.comma_when.get(&scope)
    }

    fn retained_alias_cleanup(
        &self,
        scope: UnitStatementId,
    ) -> Option<&UnitRetainedConditionalAliasCleanup> {
        self.retained_aliases.scope(scope)
    }
    fn retained_alias_view(
        &self,
        call: UnitExpressionId,
    ) -> Option<&UnitRetainedConditionalAliasCleanup> {
        self.retained_aliases.call(call)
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

    fn thin_owned_delivery_at(&self, call: UnitExpressionId) -> Option<&UnitThinOwnedDelivery> {
        self.thin_owned_deliveries
            .get(&call)
            .filter(|fact| fact.is_direct())
    }

    fn thin_owned_forward_at(&self, call: UnitExpressionId) -> Option<&UnitThinOwnedDelivery> {
        self.thin_owned_deliveries
            .get(&call)
            .filter(|fact| fact.relay_source().is_some())
    }

    fn pending_owned_callable_at(
        &self,
        call: UnitExpressionId,
    ) -> Option<&UnitPendingOwnedCallable> {
        self.pending_owned_aborts.get(&call)
    }

    fn retained_map_choice(&self, scope: UnitStatementId) -> Option<&UnitRetainedMapChoiceReceipt> {
        self.ordinary_retained_map_choice(scope)
    }

    fn retained_map_choice_at(
        &self,
        call: UnitExpressionId,
    ) -> Option<&UnitRetainedMapChoiceReceipt> {
        self.ordinary_retained_map_choice_at(call)
    }

    fn map_callback_choice(&self, call: UnitExpressionId) -> Option<&UnitMapCallbackChoice> {
        self.map_callback_choices.get(&call)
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
    fn callable_origins(&self) -> Option<&[UnitCallableOriginFact]> {
        Some(CompilationUnitOwnership::callable_origins(self))
    }

    fn closures(&self) -> Option<&[UnitClosureDescriptor]> {
        Some(CompilationUnitOwnership::closures(self))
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
    fn conditional_owners(&self) -> Option<&UnitConditionalOwners> {
        Some(CompilationUnitOwnership::conditional_owners(self))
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
    fn has_named_drop(&self, symbol: UnitSymbolId) -> bool {
        CompilationUnitOwnership::has_named_drop(self, symbol)
    }
    fn field_replacement(
        &self,
        expression: UnitExpressionId,
    ) -> Option<&super::super::UnitFieldReplaceOwnershipPlan> {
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
    ) -> Option<&super::super::UnitOwnershipPrimitiveOwnershipPlan> {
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
