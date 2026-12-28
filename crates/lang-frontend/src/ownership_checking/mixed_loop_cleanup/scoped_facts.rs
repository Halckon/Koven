//! Borrowed planner projections; never an admitted ordinary Unit.
use crate::name_resolution::{DeclarationId, UnitSymbolId};
use crate::ownership_checking::{borrow_result::UnitBorrowResults, preflight::*, *};
use crate::type_checking::{
    CompilationUnitTypes, UnitCallableTarget, UnitExpressionId, UnitFinalTypeReceipt, UnitItemId,
    UnitStatementId, ValidatedCompilationUnitTypes,
};
use std::collections::HashMap;

/// Original transaction and its scoped planner rows. Never a whole-Unit admission.
#[derive(Debug)]
pub struct MixedLoopFacts<'a> {
    raw: &'a CompilationUnitOwnership,
    proof: &'a MixedLoopCleanupProof,
    ordered: &'a [UnitDropFact],
    private_iteration: Option<&'a UnitIterationOwnershipPlan>,
}

impl MixedLoopCleanupProof {
    /// Bind only the transaction that produced the exact retained callback.
    pub fn scoped_facts<'a>(
        &'a self,
        typed: &ValidatedCompilationUnitTypes,
        final_types: &UnitFinalTypeReceipt,
        raw: &'a CompilationUnitOwnership,
    ) -> Option<MixedLoopFacts<'a>> {
        let plan = if self.plan.has_invariant_peer_compound() {
            self.validated_plan_with_invariant_outer(typed, final_types, raw)?
        } else {
            self.validated_plan(typed, final_types, raw)?
        };
        plan.retained_callback.as_ref()?;
        Some(MixedLoopFacts {
            raw,
            proof: self,
            ordered: self.ordinary.as_deref()?,
            private_iteration: None,
        })
    }
}

impl<'a> MixedLoopFacts<'a> {
    /// Restrict iteration lookup to one checked sibling body chosen by a private
    /// forwarding route. This checks ownership identity, not the worker ABI.
    pub fn for_private_list_hop(
        &self,
        typed: &CompilationUnitTypes,
        owner: UnitItemId,
        declaration: DeclarationId,
        forward: UnitExpressionId,
        statement: UnitStatementId,
    ) -> Option<Self> {
        if self.private_iteration.is_some()
            || !std::sync::Arc::ptr_eq(&self.proof.typed, typed.analysis_owner())
            || !self.proof.matches_ownership(self.raw)
        {
            return None;
        }
        let receipt = self.proof.private_list_iteration.as_deref()?;
        if !receipt.matches(
            typed,
            self.proof.marker.expression().source_unit(),
            self.raw.drops(),
        ) {
            return None;
        }
        Some(Self {
            raw: self.raw,
            proof: self.proof,
            ordered: self.ordered,
            private_iteration: Some(receipt.at_hop(owner, declaration, forward, statement)?),
        })
    }

    /// Both addresses must be preserved across instance planning and emission.
    pub fn matches(&self, raw: &CompilationUnitOwnership, proof: &MixedLoopCleanupProof) -> bool {
        self.private_iteration.is_none()
            && std::ptr::eq(self.raw, raw)
            && std::ptr::eq(self.proof, proof)
            && proof.matches_ownership(raw)
    }
}

impl sealed::Sealed for MixedLoopFacts<'_> {}

// Delegate to the trait, not to similarly named unsealed inherent queries.
macro_rules! forward {
    ($( $name:ident ( $($arg:ident : $ty:ty),* $(,)? ) -> $out:ty; )*) => {
        $(fn $name(&self, $($arg:$ty),*) -> $out {
            let facts: &dyn UnitLoweringFacts = self.raw;
            facts.$name($($arg),*)
        })*
    };
}
impl UnitPreflightFacts for MixedLoopFacts<'_> {
    fn map_iterations(&self) -> &[UnitMapIterationOwnershipPlan] {
        if self.private_iteration.is_some() {
            return &[];
        }
        UnitPreflightFacts::map_iterations(self.raw)
    }

    forward! {
        same_backing_range(_item: crate::type_checking::UnitItemId) -> Option<&SameBackingRangeRetirement>;
        closed_range_join_controls() -> HashMap<UnitSymbolId, UnitExpressionId>;
        alias_range_replacement_controls() -> HashMap<UnitSymbolId, UnitExpressionId>;
        closed_range_join_authorities() -> HashMap<UnitSymbolId, ClosedRangeJoinControl>;
        named_range_loop_reuse_controls() -> HashMap< UnitSymbolId, ( UnitExpressionId, Option<NamedRangeLoopTransfer<UnitExpressionId>>, ), >;
        named_range_loop_reuse_receipts() -> HashMap<UnitSymbolId, NamedRangeLoopReuseControl>;
        named_range_observer_continuations() -> HashMap<crate::type_checking::UnitStatementId, NamedRangeLoopContinuation>;
        derived_named_range_returns() -> HashMap<crate::type_checking::UnitStatementId, DerivedNamedRangeReturn>;
        continuing_range_pairs() -> HashMap<crate::type_checking::UnitStatementId, ContinuingRangePair>;
        binding_kind(symbol: UnitSymbolId) -> Option<OwnershipBindingKind>;
        borrow_call_prefix_ends() -> &[UnitBorrowCallPrefixEndFact];
        borrow_forward_transports() -> &[UnitBorrowForwardTransportFact];
        conditional_range_custody(_outer: UnitExpressionId) -> Option<&crate::ownership_checking::ConditionalRangeCustody>;
        paired_range_retirement(_outer: UnitExpressionId) -> Option<&crate::ownership_checking::PairedRangeRetirement>;
        borrow_results() -> &UnitBorrowResults;
        borrow_return_origins() -> &[BorrowReturnOriginFact<crate::type_checking::UnitExpressionId, UnitLoanTarget>];
        call_argument_contracts() -> &[UnitCallArgumentOwnershipContract];
        field_replacements() -> &[UnitFieldReplaceOwnershipPlan];
        formed_owned_locals() -> &[UnitSymbolId];
        loans() -> &[UnitLoanFact];
        nullable_when(control: UnitExpressionId) -> Option<&UnitNullableWhenOwnershipPlan>;
        fresh_list_body_borrows() -> HashMap<UnitSymbolId, &UnitIterationOwnershipPlan>;
        no_carry_branches() -> &[UnitLoopBranchNoCarryFact];
        no_carry_break_branches() -> &[UnitLoopBreakBranchNoCarryFact];
        no_carry_break_prefixes() -> &[UnitLoopBreakPrefixFact];
        no_carry_counter_branches() -> &[UnitLoopCounterBranchNoCarryFact];
        no_carry_counter_break_branches() -> &[UnitLoopCounterBreakBranchNoCarryFact];
        no_carry_loops() -> &[UnitLoopNoCarryFact];
        no_carry_prefix_counter_breaks() -> &[UnitLoopPrefixCounterBreakFact];
        owns_no_carry_branch(fact: &UnitLoopBranchNoCarryFact) -> bool;
        owns_no_carry_break_branch(fact: &UnitLoopBreakBranchNoCarryFact) -> bool;
        owns_no_carry_break_prefix(fact: &UnitLoopBreakPrefixFact) -> bool;
        owns_no_carry_counter_branch(fact: &UnitLoopCounterBranchNoCarryFact) -> bool;
        owns_no_carry_counter_break_branch(fact: &UnitLoopCounterBreakBranchNoCarryFact) -> bool;
        owns_no_carry_loop(fact: &UnitLoopNoCarryFact) -> bool;
        owns_no_carry_prefix_counter_break(fact: &UnitLoopPrefixCounterBreakFact) -> bool;
    }
}
impl UnitLoweringFacts for MixedLoopFacts<'_> {
    fn map_iteration(&self, statement: UnitStatementId) -> Option<&UnitMapIterationOwnershipPlan> {
        if self.private_iteration.is_some() {
            return None;
        }
        UnitLoweringFacts::map_iteration(self.raw, statement)
    }

    fn iteration_cleanup_at(&self, point: UnitDropPoint) -> Option<&[UnitIterationCleanupAction]> {
        if let Some(plan) = self.private_iteration {
            return plan
                .exits()
                .iter()
                .find(|exit| exit.point() == point)
                .map(UnitIterationExitPlan::actions);
        }
        UnitLoweringFacts::iteration_cleanup_at(self.raw, point)
    }

    fn ordinary_iterations(&self) -> Option<&[UnitIterationOwnershipPlan]> {
        if self.private_iteration.is_some() {
            // Refine's whole-Unit cache must not consume a body-local slice.
            return None;
        }
        UnitLoweringFacts::ordinary_iterations(self.raw)
    }

    fn iteration(&self, statement: UnitStatementId) -> Option<&UnitIterationOwnershipPlan> {
        if let Some(plan) = self.private_iteration {
            return (plan.descriptor().statement() == statement).then_some(plan);
        }
        UnitLoweringFacts::iteration(self.raw, statement)
    }

    forward! {
        box_shared_argument(_call: UnitExpressionId) -> Option<&UnitBoxSharedArgumentFact>;
        indexed_copy_field_owner(_member: UnitExpressionId) -> Option<crate::name_resolution::UnitSymbolId>;
        nested_range_binding(_binding: crate::name_resolution::UnitSymbolId) -> Option<&NestedRangeBinding>;
        alternative_owned_terminal(_scope: UnitStatementId) -> Option<&[crate::ownership_checking::AlternativeOwnedTerminalPlan; 2]>;
        shared_rotation(_typed: &crate::type_checking::CompilationUnitTypes, _declaration: crate::name_resolution::DeclarationId, _item: crate::type_checking::UnitItemId) -> Option<crate::ownership_checking::UnitRotationDeclaration>;
        requires_shared_rotation(_item: crate::type_checking::UnitItemId) -> bool;
        direct_shared(_typed: &crate::type_checking::CompilationUnitTypes, _owner: crate::name_resolution::DeclarationId, _item: crate::type_checking::UnitItemId) -> Option<&crate::ownership_checking::UnitDirectSharedDeclaration>;
        scoped_nested_callable(_item: crate::type_checking::UnitItemId) -> Option<&crate::ownership_checking::ScopedNestedCallableReceipt>;
        conditional_break(_typed: &crate::type_checking::CompilationUnitTypes, _item: crate::type_checking::UnitItemId) -> Option<crate::ownership_checking::ConditionalBreakInputs<'_>>;
        nullable_owned_loop(_typed: &crate::type_checking::CompilationUnitTypes, _item: crate::type_checking::UnitItemId) -> Option<&crate::ownership_checking::SealedNullableLoop>;
        requires_named_owned_body(item: crate::type_checking::UnitItemId) -> bool;
        selected_owned_function(_function: crate::type_checking::UnitItemId) -> Option<&UnitSelectedOwnedLoop>;
        selected_owned_loop(_provider: UnitStatementId) -> Option<&UnitSelectedOwnedLoop>;
        mixed_owned_break(_scope: UnitStatementId) -> Option<&UnitMixedOwnedBreak>;
        mixed_owned_wrapper(_scope: UnitStatementId) -> Option<&UnitMixedOwnedWrapper>;
        comma_when_cleanup(_scope: UnitStatementId) -> Option<&crate::ownership_checking::UnitCommaWhenCleanup>;
        previous_pick_cleanup(_scope: UnitStatementId) -> Option<&UnitPreviousPickCleanup>;
        previous_choice_cleanup(_scope: UnitStatementId) -> Option<&UnitPreviousChoiceCleanup>;
        previous_choice_wrapper(_wrapper: UnitExpressionId) -> Option<&UnitPreviousChoiceCleanup>;
        owned_conditional_alias_cleanup(_scope: UnitStatementId) -> Option<&UnitOwnedConditionalAliasCleanup>;
        common_backing_cleanup(_scope: UnitStatementId) -> Option<&UnitCommonBackingCleanup>;
        replacement_choice_cleanup(_scope: UnitStatementId) -> Option<&UnitReplacementChoiceCleanup>;
        nested_callable_cleanup(_scope: UnitStatementId) -> Option<&UnitNestedCallableCleanup>;
        pending_owned_callable_at(_call: UnitExpressionId) -> Option<&UnitPendingOwnedCallable>;
        callback_cleanup(_call: UnitExpressionId) -> Option<&UnitCallbackCleanup>;
        named_callable_cleanup(_call: UnitExpressionId) -> Option<&UnitNamedCallableCleanup>;
        computed_callee_cleanup(_call: UnitExpressionId) -> Option<&UnitComputedCalleeCleanup>;
        guarded_capture_layout(_wrapper: UnitExpressionId) -> Option<&UnitGuardedCaptureLayout>;
        is_compatible_with(typed: &ValidatedCompilationUnitTypes) -> bool;
        loan_action_observations() -> &[UnitLoanActionObservation];
        bindings() -> &[UnitOwnershipBindingDescriptor];
        borrow_binding_transports() -> &[UnitBorrowBindingTransportFact];
        borrow_call_handoffs() -> &[UnitBorrowCallHandoffFact];
        return_borrow_retirements_at(_producer: UnitExpressionId) -> &[ReturnBorrowRetirement];
        call_argument_completed(expression: UnitExpressionId) -> bool;
        call_may_dispatch(call: UnitExpressionId) -> Option<bool>;
        call_site_was_entered(expression: UnitExpressionId) -> bool;
        interpolation_evaluations() -> &[UnitInterpolationEvaluation];
        callable_origin(expression: UnitExpressionId) -> Option<UnitCallableOriginFact>;
        captures() -> &[UnitClosureCaptureDescriptor];
        closure(expression: UnitExpressionId) -> Option<UnitClosureDescriptor>;
        closure_callable_return(target: UnitCallableTarget) -> Option<&UnitClosureCallableReturnSummary>;
        conditional_receiver_deliveries() -> &[UnitConditionalReceiverDeliveryFact];
        conditional_receiver_delivery(call: UnitExpressionId) -> Option<UnitConditionalReceiverDeliveryFact>;
        conditional_receiver_drops() -> &[UnitConditionalReceiverDropFact];
        construction_plans() -> &[UnitConstructionOwnershipPlan];
        deferred() -> &[UnitOwnershipDeferredFact];
        delegations() -> &[UnitDelegationOwnershipPlan];
        direct_call_loan_ends() -> &[UnitDirectCallLoanEndFact];
        class_result_argument_unwinds() -> &[UnitDirectCallLoanEndFact];
        singleton_temporary_argument_unwinds() -> &[UnitDirectCallLoanEndFact];
        field_replacement(expression: UnitExpressionId) -> Option<&crate::ownership_checking::UnitFieldReplaceOwnershipPlan>;
        lambda_was_entered(expression: UnitExpressionId) -> bool;
        non_null_assertion(expression: UnitExpressionId) -> Option<&UnitNonNullAssertionOwnershipPlan>;
        nullable_when_use(argument: UnitExpressionId) -> Option<&UnitNullableWhenUseFact>;
        owner_observations() -> &[UnitOwnerObservation];
        ownership_primitive(expression: UnitExpressionId) -> Option<&crate::ownership_checking::UnitOwnershipPrimitiveOwnershipPlan>;
        pointer_callable_return(target: UnitCallableTarget) -> Option<&UnitPointerCallableReturnSummary>;
        rc_effects() -> &[UnitRcOwnershipEffect];
        receiver_call_prefix_ends() -> &[UnitReceiverCallPrefixEndFact];
        normal_member_borrow_transports() -> &[UnitBorrowCallTransportFact];
        receiver_call_return_ends() -> &[UnitReceiverCallReturnEndFact];
        receiver_fact(call: UnitExpressionId) -> Option<&UnitReceiverOwnershipFact>;
        receiver_facts() -> &[UnitReceiverOwnershipFact];
        string_effect(expression: UnitExpressionId) -> Option<UnitStringOwnershipEffect>;
        value_deliveries() -> &[UnitValueDeliveryFact];
    }
    fn conditional_alias_cleanup(
        &self,
        scope: UnitStatementId,
    ) -> Option<&UnitConditionalAliasCleanup> {
        self.proof
            .alias
            .as_deref()
            .or(self.proof.independent_alias.as_deref())
            .filter(|row| row.scope() == scope)
            .or_else(|| UnitLoweringFacts::conditional_alias_cleanup(self.raw, scope))
    }

    fn conditional_alias_view(
        &self,
        call: UnitExpressionId,
    ) -> Option<&UnitConditionalAliasCleanup> {
        self.proof
            .alias
            .as_deref()
            .or(self.proof.independent_alias.as_deref())
            .filter(|row| row.points().1 == call)
            .or_else(|| UnitLoweringFacts::conditional_alias_view(self.raw, call))
    }
    fn drops(&self) -> &[UnitDropFact] {
        self.ordered
    }
}
