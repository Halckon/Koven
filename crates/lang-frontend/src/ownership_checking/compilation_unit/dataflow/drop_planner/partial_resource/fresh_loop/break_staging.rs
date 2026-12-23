//! Private staging of one checked invariant outer owner on a Break path.
//! The original planner performs all cleanup; only a real entry/exit observation
//! can release the staged body plan to the ordinary final sealing transaction.
use super::*;
use crate::ownership_checking::MixedLoopPlan;

pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct PendingOuterBreak
{
    outer: Box<outer_observation::Probe>,
    marker: UnitOwnershipDeferredFact,
    plan: MixedLoopPlan,
    before: bool,
}

impl Watch {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn is_outer_break(
        &self,
    ) -> bool {
        self.outer.is_some()
            && self
                .expected
                .is_some_and(|guard| guard.role == TransferExit::Break)
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn stage_outer_break(
        mut self,
        checker: &Checker<'_>,
        backedge: &ValueState,
        body_facts: &[PlannerDropFact],
        deferred: &[UnitOwnershipDeferredFact],
    ) -> Option<PendingOuterBreak> {
        if !self.is_outer_break() {
            return None;
        }
        self.outer
            .as_mut()?
            .natural(self.statement, true, backedge, body_facts);
        let (marker, plan) = self.mixed_plan(checker, backedge, body_facts, deferred)?;
        Some(PendingOuterBreak {
            outer: self.outer.take()?,
            marker,
            plan,
            before: false,
        })
    }
}
impl PendingOuterBreak {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn before_exit(
        &mut self,
        (statement, condition): (UnitStatementId, UnitExpressionId),
        (depth, boundaries): (usize, &[usize]),
        state: &ValueState,
    ) {
        self.before = self
            .outer
            .matches_header_exit(statement, condition, depth, boundaries, state);
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn finish(
        mut self,
        (statement, condition): (UnitStatementId, UnitExpressionId),
        (depth, boundaries): (usize, &[usize]),
        state: &ValueState,
        raw: &[PlannerDropFact],
    ) -> Option<(UnitOwnershipDeferredFact, MixedLoopPlan)> {
        if !self.before
            || !raw.is_empty()
            || !self
                .outer
                .matches_header_exit(statement, condition, depth, boundaries, state)
        {
            return None;
        }
        self.plan.confirm_outer_break_exit(statement, condition)?;
        Some((self.marker, self.plan))
    }
}
