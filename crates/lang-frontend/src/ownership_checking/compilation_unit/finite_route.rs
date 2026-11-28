//! Exact finite partition, before the normal unsuccessful-analysis gates.
use super::*;
use crate::ownership_checking::UnitSelectedOwnedLoopRole;

pub(super) struct Projection<'a> {
    pub(super) iterations: &'a mut Vec<UnitIterationOwnershipPlan>,
    pub(super) iteration_required_exits:
        &'a mut Vec<(UnitStatementId, UnitIterationExitKind, UnitDropPoint)>,
    pub(super) iteration_owner_scopes: &'a mut Vec<(UnitStatementId, UnitDropTarget, bool)>,
    pub(super) iteration_loan_ends: &'a [(UnitDropPoint, UnitIterationCleanupAction)],
    pub(super) iteration_conditional_scopes:
        &'a [(UnitConditionalReceiverDropFact, Vec<UnitStatementId>)],
    pub(super) conditional_receiver_drops: &'a [UnitConditionalReceiverDropFact],
    pub(super) drops: &'a mut Vec<UnitDropFact>,
}

impl Projection<'_> {
    pub(super) fn partition(&mut self, plan: &UnitSelectedOwnedLoop) -> bool {
        let provider = plan.provider();
        let Some(template) = plan.provider_template() else {
            return false;
        };
        if !matches!(self.iterations.as_slice(), [only]
                if only.descriptor() == template.descriptor()
                && only.source_kind() == template.source_kind()
                && only.source_access() == template.source_access()
                && only.bindings() == template.bindings())
        {
            return false;
        }
        let normal = plan.normal();
        let [(body_end, _), (same, _)] = normal else {
            return false;
        };
        if body_end != same {
            return false;
        }
        let (kind, expected_point) = plan.completed_edge();
        if expected_point != *body_end {
            return false;
        }
        let loop_exit = UnitDropPoint::LoopExit(provider);
        let returned = UnitDropPoint::CallReturn(plan.terminal_inputs().2);
        let first = plan.retire_first();
        let affected = [first.point(), *body_end, loop_exit, returned];
        let mut expected = vec![first];
        for (point, action) in plan.actions(UnitSelectedOwnedLoopRole::ZeroThin) {
            if let UnitIterationCleanupAction::Drop(fact) = action {
                if *point != fact.point() {
                    return false;
                }
                expected.push(*fact);
            }
        }
        if expected.len() != 4
            || !self
                .drops
                .iter()
                .filter(|fact| affected.contains(&fact.point()))
                .eq(expected.iter())
            || self
                .conditional_receiver_drops
                .iter()
                .any(|fact| affected.contains(&fact.point()))
            || self
                .iteration_loan_ends
                .iter()
                .any(|(point, _)| affected.contains(point))
            || self
                .iteration_conditional_scopes
                .iter()
                .any(|(_, scopes)| scopes.contains(&provider))
            || !self.iteration_required_exits.iter().eq([
                (provider, kind, *body_end),
                (provider, UnitIterationExitKind::Exhaustion, loop_exit),
            ]
            .iter())
        {
            return false;
        }
        self.iterations
            .retain(|row| row.descriptor().statement() != provider);
        self.iteration_required_exits
            .retain(|(owner, _, _)| *owner != provider);
        self.iteration_owner_scopes
            .retain(|(owner, _, _)| *owner != provider);
        self.drops.retain(|fact| !affected.contains(&fact.point()));
        true
    }
}

// Explicit per-invocation test policy; neither stored in the compiler nor
// reachable through public analysis. Force a missing actual row, not a flag on
// the success branch.
#[cfg(test)]
#[derive(Clone, Copy, Default)]
pub(super) enum TestPolicy {
    #[default]
    Normal,
    DisableCandidate,
    RemoveMirrorDrop,
    ObserveRotation,
}

#[cfg(test)]
mod tests;
