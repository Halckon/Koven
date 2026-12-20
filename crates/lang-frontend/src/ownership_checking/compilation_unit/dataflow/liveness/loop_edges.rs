//! Backward live-in fixed points for while, for-provider and unconditional loop edges.
use super::{
    Builder, ExpressionId, ExpressionUse, LiveSet, OwnershipCheckingError, StatementId,
    UnitStatementId,
};

impl Builder<'_, '_> {
    pub(super) fn while_live_in(
        &mut self,
        id: StatementId,
        condition: ExpressionId,
        body: StatementId,
        live_after: LiveSet,
    ) -> Result<LiveSet, OwnershipCheckingError> {
        // The condition can kill exit-live values before control reaches either edge.
        let (can_enter, can_skip) = self.checker.ordinary_condition_outcomes(condition);
        let can_skip = can_skip && !self.checker.constructor_while_returns(id, condition, body);
        let mut header = LiveSet::new();
        loop {
            self.loop_stack.push((live_after.clone(), header.clone()));
            let body_in = if can_enter {
                self.statement(body, header.clone())?
            } else {
                LiveSet::new()
            };
            self.loop_stack.pop();
            let mut condition_after = body_in;
            if can_skip {
                condition_after.extend(live_after.iter().copied());
            }
            let next = self.expression(condition, ExpressionUse::Read, condition_after)?;
            if next == header {
                return Ok(next);
            }
            header.extend(next);
        }
    }

    pub(super) fn for_live_in(
        &mut self,
        id: StatementId,
        source: ExpressionId,
        body: StatementId,
        live_after: LiveSet,
    ) -> Result<LiveSet, OwnershipCheckingError> {
        if self.diverges(self.checker.unit_expression(source)) {
            return self.expression(source, ExpressionUse::Read, LiveSet::new());
        }
        let bindings = self
            .checker
            .typed
            .diagnostic_sequential_iteration(UnitStatementId::new(self.checker.source_unit, id))
            .map(|plan| plan.binding().symbols().collect::<Vec<_>>())
            .or_else(|| {
                self.checker
                    .typed
                    .diagnostic_map_iteration(UnitStatementId::new(self.checker.source_unit, id))
                    .map(|plan| plan.bindings().to_vec())
            })
            .unwrap_or_default();
        let mut header = live_after.clone();
        loop {
            self.loop_stack.push((live_after.clone(), header.clone()));
            let mut body_in = self.statement(body, header.clone())?;
            self.loop_stack.pop();
            // Each iteration defines these borrowed values; they are not live before Acquire.
            for symbol in &bindings {
                body_in.remove(symbol);
            }
            let mut next = live_after.clone();
            next.extend(body_in);
            if next == header {
                return self.expression(source, ExpressionUse::Read, next);
            }
            header.extend(next);
        }
    }

    pub(super) fn loop_live_in(
        &mut self,
        body: StatementId,
        live_after: LiveSet,
    ) -> Result<LiveSet, OwnershipCheckingError> {
        // Only break edges reach live_after; the backedge may overwrite those owners.
        let mut header = LiveSet::new();
        loop {
            self.loop_stack.push((live_after.clone(), header.clone()));
            let next = self.statement(body, header.clone())?;
            self.loop_stack.pop();
            if next == header {
                return Ok(next);
            }
            header.extend(next);
        }
    }
}
