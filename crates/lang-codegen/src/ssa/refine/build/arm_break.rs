//! Observe only the selected actual break, before and after its real cleanup.
use super::branch_no_carry::BranchLease;
use super::*;
pub(super) struct ArmBreak {
    lease: BranchLease,
    expression: UnitExpressionId,
    from: BlockRef,
    target: BlockRef,
}
impl Builder<'_, '_> {
    pub(super) fn arm_break_entry(
        &self,
        expression: ExpressionId,
        is_break: bool,
        frame: LoopFrame,
        span: Span,
    ) -> Result<Option<ArmBreak>, LoweringError> {
        let id = self.unit(expression);
        let Some(p) = self.body.arm_loop_plans.loops.iter().find(|p| {
            p.fact.arms()[0].loop_statement() == frame.statement
                && (p.tail_break.is_some() || p.counter_break.is_some())
        }) else {
            return Ok(None);
        };
        let (expected, observed, expected_from) = if let Some(cb) = &p.counter_break {
            (
                cb.fact.break_expression(),
                cb.observed,
                cb.split.map(|bs| bs[1]),
            )
        } else {
            let b = p
                .tail_break
                .as_ref()
                .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
            (b.expression, b.observed, p.join)
        };
        let from = self.current(span)?;
        if !is_break
            || expected != id
            || observed.is_some()
            || expected_from != Some(from)
            || p.blocks.map(|b| b[4]) != Some(frame.exit)
            || frame.seq_for.is_some()
            || frame.map_for.is_some()
            || frame.loans != self.pending_call_loans.len()
            || self.outer_loop_views() != self.active_views.len()
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        let lease = self
            .arm_loop_lease(frame.statement.statement(), span)?
            .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
        Ok(Some(ArmBreak {
            lease,
            expression: id,
            from,
            target: frame.exit,
        }))
    }
    pub(super) fn arm_break_emitted(
        &mut self,
        token: Option<ArmBreak>,
        target: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(t) = token else { return Ok(()) };
        self.arm_boundary(Some(&t.lease), span)?;
        if target != t.target
            || !matches!(self.body.blocks[t.from.0].terminator.as_ref().map(|t|&t.0),Some(RTerm::Goto(to)) if *to==target)
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        #[cfg(test)]
        if super::super::arm_loop_receipt::skip_break_capture() {
            return Ok(());
        }
        if let Some(cb) = self
            .body
            .arm_loop_plans
            .loops
            .iter_mut()
            .filter_map(|p| p.counter_break.as_mut())
            .find(|b| b.fact.break_expression() == t.expression)
        {
            #[cfg(test)]
            if super::super::arm_loop_receipt::skip_counter_break_capture() {
                return Ok(());
            }
            if cb.break_span != span || cb.observed.replace((t.from, target)).is_some() {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            Ok(())
        } else {
            self.body
                .arm_loop_plans
                .record_break(t.expression, t.from, target, span)
        }
    }
}
