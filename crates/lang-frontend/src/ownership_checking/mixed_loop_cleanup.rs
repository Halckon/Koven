//! Explicitly requested mixed-loop preparation; never an admitted whole Unit.
use std::{cell::RefCell, sync::Arc};

use crate::{
    name_resolution::{
        DeclarationId, SourceUnitInput, UnitSymbolId, ValidatedCompilationUnitNames,
    },
    source::{SourceMap, Span},
    type_checking::{
        CompilationUnitTypes, TypeEnvironment, UnitExpressionId, UnitFinalTypeReceipt, UnitItemId,
        UnitStatementId, UnitTypeId, ValidatedCompilationUnitTypes,
    },
};

use super::{
    CompilationUnitOwnership, OwnershipCheckingError, UnitDropFact, UnitDropPoint,
    UnitOwnershipDeferredFact, compilation_unit::check_with_mixed_loop_capture,
};

/// Exact physical continuation of the authored mixed-loop arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixedLoopTransfer {
    /// Next iteration of the identified while.
    Continue,
    /// Exit from the identified while.
    Break,
    /// Bare Unit return in the identified caller.
    Return,
}

/// Read-only projection of one observed pair; does not authorize execution.
#[derive(Debug)]
pub struct MixedLoopPlan {
    /// Containing source-qualified callable.
    pub caller: UnitItemId,
    /// Exact enclosing loop, its condition and body.
    pub loop_scope: (UnitStatementId, UnitExpressionId, UnitStatementId),
    /// Exact merge control and retained arm of the conditional owner.
    pub split: (UnitExpressionId, usize),
    /// Source binding, original formation, origin and resource type.
    pub generation: (UnitSymbolId, UnitExpressionId, Span, UnitTypeId),
    /// Source call, argument and resolved declaration that consumes ownership.
    pub move_call: (UnitExpressionId, UnitExpressionId, DeclarationId),
    /// Authored exit guard, runtime condition, selected arm and jump.
    pub guard: (
        UnitExpressionId,
        UnitExpressionId,
        UnitStatementId,
        UnitExpressionId,
    ),
    /// Physical explicit transfer kind, not inferred from the target block.
    pub transfer: MixedLoopTransfer,
    /// Natural and explicit cleanup points, in that order.
    pub points: [UnitDropPoint; 2],
    /// Existing ordinary actions of both points, preserving planner order.
    pub actions: [Vec<UnitDropFact>; 2],
}

/// Opaque actual planner observation bound to the exact typed analysis.
#[derive(Debug)]
pub struct MixedLoopCleanupProof {
    typed: Arc<()>,
    ownership: Option<Arc<()>>,
    marker: UnitOwnershipDeferredFact,
    plan: MixedLoopPlan,
    ordinary: Option<Vec<UnitDropFact>>,
}

impl MixedLoopCleanupProof {
    /// Pair this forwarded plan with the exact sealed planner transaction,
    /// not a second ownership pass over an otherwise identical typed Unit.
    pub fn matches_ownership(&self, owned: &CompilationUnitOwnership) -> bool {
        self.ownership.as_ref().is_some_and(|owner| {
            Arc::ptr_eq(owner, owned.mixed_loop_analysis_owner())
                && owned.diagnostics().is_empty()
                && owned.deferred() == [self.marker]
        })
    }

    /// Expose the selected plan only when all three stage products belong to
    /// this scoped preparation; this does not authorize an arbitrary entry root.
    pub fn validated_plan(
        &self,
        typed: &ValidatedCompilationUnitTypes,
        final_types: &UnitFinalTypeReceipt,
        owned: &CompilationUnitOwnership,
    ) -> Option<&MixedLoopPlan> {
        (owned.is_compatible_with(typed)
            && self.matches_ownership(owned)
            && Arc::ptr_eq(&self.typed, typed.types().analysis_owner())
            && final_types.is_same_analysis(typed.types()))
        .then_some(&self.plan)
    }

    /// Expose only the exact caller, owner and authored transfer in the same analysis.
    pub fn for_site(
        &self,
        typed: &CompilationUnitTypes,
        final_types: &UnitFinalTypeReceipt,
        caller: UnitItemId,
        root: UnitSymbolId,
        jump: UnitExpressionId,
    ) -> Option<&MixedLoopPlan> {
        (Arc::ptr_eq(&self.typed, typed.analysis_owner())
            && final_types.is_same_analysis(typed)
            && self.plan.caller == caller
            && self.plan.generation.0 == root
            && self.plan.guard.3 == jump)
            .then_some(&self.plan)
    }
}

/// The output of one explicitly opted-in ownership transaction. Nested or
/// unrelated checks have no observer unless the caller passes this sink.
#[derive(Default)]
pub(super) struct Capture(RefCell<Vec<MixedLoopCleanupProof>>);

impl Capture {
    pub(super) fn observe(
        &self,
        typed: &CompilationUnitTypes,
        marker: UnitOwnershipDeferredFact,
        plan: MixedLoopPlan,
    ) {
        self.0.borrow_mut().push(MixedLoopCleanupProof {
            typed: Arc::clone(typed.analysis_owner()),
            ownership: None,
            marker,
            plan,
            ordinary: None,
        });
    }

    // Only at the ordinary fail-closed boundary, after the completed source
    // traversal committed its original rows and before they are discarded.
    pub(super) fn record_rejected_drops(
        &self,
        typed: &CompilationUnitTypes,
        deferred: &[UnitOwnershipDeferredFact],
        drops: impl FnOnce() -> Vec<UnitDropFact>,
    ) {
        if let [row] = self.0.borrow_mut().as_mut_slice()
            && deferred == [row.marker]
            && Arc::ptr_eq(&row.typed, typed.analysis_owner())
            && row.ordinary.is_none()
        {
            row.ordinary = Some(drops());
        }
    }
}

/// Check once and collect one exact mixed edge pair and the original planner's
/// drops from that refused source after validating final types for the same Unit.
/// The returned product still refuses ordinary admission.
pub fn prepare_mixed_loop_cleanup(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &ValidatedCompilationUnitTypes,
    final_types: &UnitFinalTypeReceipt,
) -> Result<(CompilationUnitOwnership, Option<MixedLoopCleanupProof>), OwnershipCheckingError> {
    prepare_final_unit(
        sources,
        inputs,
        names,
        environment,
        typed,
        final_types,
        false,
    )
}

/// Stage optional local indexed-return facts in the same final-typed pass.
/// This does not authorize lowering and the exact refusal remains published.
pub(crate) fn prepare_final_unit(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &ValidatedCompilationUnitTypes,
    final_types: &UnitFinalTypeReceipt,
    publish_indexed_local: bool,
) -> Result<(CompilationUnitOwnership, Option<MixedLoopCleanupProof>), OwnershipCheckingError> {
    if !final_types.is_same_analysis(typed.types()) {
        return Err(OwnershipCheckingError::MismatchedCompilationUnitTypes);
    }
    let capture = Capture::default();
    let mut owned = check_with_mixed_loop_capture(
        sources,
        inputs,
        names,
        environment,
        typed,
        &capture,
        publish_indexed_local,
    )?;
    let mut rows = capture.0.into_inner();
    let proof = if rows.len() == 1 && owned.diagnostics().is_empty() {
        rows.pop().and_then(|mut row| {
            if !Arc::ptr_eq(&row.typed, typed.types().analysis_owner())
                || !owned.is_compatible_with(typed)
                || owned.deferred() != [row.marker]
            {
                return None;
            }
            let drops = row.ordinary.take()?;
            if !row
                .plan
                .points
                .iter()
                .zip(&row.plan.actions)
                .all(|(point, actions)| {
                    drops
                        .iter()
                        .filter(|fact| fact.point() == *point)
                        .eq(actions.iter())
                })
                || !owned
                    .restore_observed_mixed_loop_drops(row.marker.expression().source_unit(), drops)
            {
                return None;
            }
            row.ownership = Some(Arc::clone(owned.mixed_loop_analysis_owner()));
            Some(row)
        })
    } else {
        None
    };
    Ok((owned, proof))
}
