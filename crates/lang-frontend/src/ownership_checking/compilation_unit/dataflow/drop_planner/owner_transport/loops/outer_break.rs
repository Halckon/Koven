//! Ordinary fresh body and real loop exit publication. A conditional Break
//! receipt remains private until the original planner exit has actually run.
use super::super::super::partial_resource::fresh_loop::{Watch, break_staging::PendingOuterBreak};
use super::*;

impl DropPlanner<'_, '_> {
    pub(super) fn stage_root_fresh_body(
        &mut self,
        watch: Watch,
        body_state: &ValueState,
        frontier: usize,
    ) -> Option<PendingOuterBreak> {
        if watch.is_outer_break() {
            return watch.stage_outer_break(
                self.checker,
                body_state,
                &self.facts[frontier..],
                &self.resource_deferred,
            );
        }
        if let Some(receipt) = self.partial_resource.seal_loop(
            watch,
            self.checker,
            body_state,
            &self.facts[frontier..],
            &self.resource_deferred,
        ) {
            self.partial_resource
                .loop_receipts
                .insert(receipt.control, receipt);
        }
        None
    }

    pub(super) fn finish_root_loop_exit(
        &mut self,
        id: StatementId,
        condition: ExpressionId,
        state: &mut ValueState,
        mut pending: Option<PendingOuterBreak>,
    ) {
        let identity = (
            UnitStatementId::new(self.checker.source_unit, id),
            self.checker.unit_expression(condition),
        );
        let frontier = self.facts.len();
        if let Some(candidate) = pending.as_mut() {
            candidate.before_exit(identity, (self.scope_depth, &self.loop_boundaries), state);
        }
        #[cfg(test)]
        if let Some(probe) = self.partial_resource.outer_probe.as_mut() {
            probe.diagnostic_exit(
                (id, condition),
                (self.scope_depth, &self.loop_boundaries),
                state,
                &[],
                false,
            );
        }
        self.drop_root_loop_exit(id, condition, state);
        #[cfg(test)]
        if let Some(probe) = self.partial_resource.outer_probe.as_mut() {
            probe.diagnostic_exit(
                (id, condition),
                (self.scope_depth, &self.loop_boundaries),
                state,
                &self.facts[frontier..],
                true,
            );
        }
        if let Some(candidate) = pending
            && let Some(plan) = candidate.finish(
                identity,
                (self.scope_depth, &self.loop_boundaries),
                state,
                &self.facts[frontier..],
            )
            && let Some(plans) = self.partial_resource.mixed_loop_plans.as_mut()
        {
            plans.push(plan);
        }
    }
}
