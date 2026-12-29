//! Private staging of one checked invariant outer owner on a Break path.
//! The original planner performs all cleanup; only a real entry/exit observation
//! can release the staged body plan to the ordinary final sealing transaction.
use super::*;
use crate::ownership_checking::MixedLoopPlan;

pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct PendingOuterBreak
{
    outer: StagedOuter,
    marker: UnitOwnershipDeferredFact,
    plan: MixedLoopPlan,
    before: bool,
}

enum StagedOuter {
    Ordinary(Box<outer_observation::Probe>),
    Composite(Box<composite_outer::Probe>),
}

impl Watch {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn is_outer_break(
        &self,
    ) -> bool {
        (self.outer.is_some() || self.composite_outer.is_some())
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
        if let Some(outer) = self.outer.as_mut() {
            outer.natural(self.statement, true, backedge, body_facts);
        }
        // mixed_plan already authenticates the actual explicit and natural
        // rows of the selected compound before retaining its original entry.
        let (marker, plan) = self.mixed_plan(checker, backedge, body_facts, deferred)?;
        let outer = match (self.outer.take(), self.composite_outer.take()) {
            (Some(outer), None) => StagedOuter::Ordinary(outer),
            (None, Some(outer)) => StagedOuter::Composite(outer),
            _ => return None,
        };
        Some(PendingOuterBreak {
            outer,
            marker,
            plan,
            before: false,
        })
    }
}
impl PendingOuterBreak {
    fn matches_exit(
        &self,
        statement: UnitStatementId,
        condition: UnitExpressionId,
        depth: usize,
        boundaries: &[usize],
        state: &ValueState,
    ) -> bool {
        match &self.outer {
            StagedOuter::Ordinary(outer) => {
                outer.matches_header_exit(statement, condition, depth, boundaries, state)
            }
            StagedOuter::Composite(outer) => {
                (statement, condition) == (self.plan.loop_scope.0, self.plan.loop_scope.1)
                    && self.plan.transfer == crate::ownership_checking::MixedLoopTransfer::Break
                    && outer.matches_header_exit(depth, boundaries, state)
            }
        }
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn before_exit(
        &mut self,
        (statement, condition): (UnitStatementId, UnitExpressionId),
        (depth, boundaries): (usize, &[usize]),
        state: &ValueState,
    ) {
        self.before = self.matches_exit(statement, condition, depth, boundaries, state);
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
            || !self.matches_exit(statement, condition, depth, boundaries, state)
        {
            return None;
        }
        self.plan.confirm_outer_break_exit(statement, condition)?;
        Some((self.marker, self.plan))
    }
}
