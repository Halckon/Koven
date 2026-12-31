//! Dynamic while CFG, reached-edge cleanup and independent lifetime proof boundaries.
use super::{Builder, LoopFrame, Lowered};
use crate::ssa::lowering_support::{LoweringError, LoweringErrorKind, error};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    ownership_checking::{UnitConditionalOwnerEdge as Edge, UnitDropPoint},
    source::Span,
    type_checking::UnitStatementId,
};

impl Builder<'_, '_> {
    pub(super) fn while_loop(
        &mut self,
        statement: StatementId,
        condition: ExpressionId,
        loop_body: StatementId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let invariant = self.invariant_while_entry(statement, span)?;
        let no_carry = self.no_carry_entry(statement, span)?;
        let arm_carry = self.arm_loop_lease(statement, span)?;
        for fact in self.inputs.owned.borrow_results().bindings() {
            if fact.binding().source_unit() == self.inputs.source_unit
                && crate::ssa::borrow_result_support::closed_while::following(
                    self.inputs.parsed,
                    self.inputs.typed,
                    self.inputs.owned,
                    fact,
                )
                .contains(&statement)
                && (self.borrowed.contains_key(&fact.binding())
                    || self.result_source_loans.contains_key(&fact.binding())
                    || !self.pending_call_loans.is_empty())
            {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
        }
        let statement = UnitStatementId::new(self.inputs.source_unit, statement);
        self.end_reassigned_loop_views(span)?;
        let header = self.body.block();
        let body_block = self.body.block();
        let finished = self.body.block();
        let exit = self.body.block();
        self.begin_mixed_nested_break(
            statement,
            self.unit(condition),
            UnitStatementId::new(self.inputs.source_unit, loop_body),
            [header, body_block, finished, exit],
            span,
        )?;
        self.begin_invariant_outer_loop(statement, [header, body_block, finished, exit], span)?;
        self.arm_loop_begin(
            statement,
            [self.current(span)?, header, body_block, finished, exit],
            span,
        )?;
        self.fresh_loop_entry(
            statement,
            [self.current(span)?, header, body_block, finished, exit],
            span,
        )?;
        self.loop_receipt_entry(
            invariant.as_ref(),
            [self.current(span)?, header, body_block, finished, exit],
            span,
        )?;
        self.header_while(
            statement,
            self.unit(condition),
            UnitStatementId::new(self.inputs.source_unit, loop_body),
            [header, body_block, finished, exit],
            span,
        )?;
        self.open_loop_while(
            statement,
            self.unit(condition),
            UnitStatementId::new(self.inputs.source_unit, loop_body),
            [header, body_block, finished, exit],
            span,
        )?;
        self.owner_while(
            statement,
            self.unit(condition),
            UnitStatementId::new(self.inputs.source_unit, loop_body),
            finished,
            exit,
            span,
        )?;
        self.conditional_owner_edge(Edge::LoopEntry(statement), span)?;
        self.goto(header, span)?;
        self.block = Some(header);
        // 条件内重新取得的视图属于本次迭代：循环体末尾与条件为假的边各自归还。
        let condition_views = self.active_views.len();
        if self.inputs.typed.constructor_while_returns(
            statement,
            self.unit(condition),
            UnitStatementId::new(self.inputs.source_unit, loop_body),
            self.inputs.scope_span(),
        ) {
            // The checked literal is still evaluated. Only its authenticated
            // true edge is emitted; ordinary while lowering remains unchanged.
            self.required(condition)?
                .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
            self.goto(body_block, span)?;
        } else {
            self.condition(condition, body_block, finished)?;
        }
        self.no_carry_boundary(no_carry.as_ref(), span)?;
        self.arm_boundary(arm_carry.as_ref(), span)?;
        self.invariant_while_boundary(invariant.as_ref(), span)?;
        self.loop_receipt_boundary(invariant.as_ref(), 2, span)?;
        self.fresh_loop_boundary(2, span)?;
        // The condition's pending outer operands also reach the loop exit.
        let exit_temporaries = self.temporaries.clone();
        let exit_views = self.active_views.clone();
        if self.body.blocks[body_block.0].has_predecessor {
            // Only an actual condition-false edge with unfinished call
            // operands needs a loan snapshot; ordinary loops do not copy
            // the short-Range registry, which retains earlier acquisitions.
            let exit_pending = (self.body.blocks[finished.0].has_predecessor
                && !self.pending_call_loans.is_empty())
            .then(|| (self.pending_call_loans.clone(), self.short_ranges.clone()));
            self.enter(body_block);
            let mark = condition_views;
            self.loops.push(LoopFrame {
                statement,
                continue_target: header,
                exit,
                loans: self.pending_call_loans.len(),
                index_loans: self.index_receiver_loans.len(),
                broken: false,
                seq_for: None,
                map_for: None,
            });
            for view in &mut self.active_views[mark..] {
                view.loop_depth += 1;
            }
            self.enter_loop_resource(
                statement,
                self.unit(condition),
                loop_body,
                [header, body_block, finished],
                span,
            )?;
            let reached = self.statement(loop_body)? != Lowered::Diverged;
            if self
                .inputs
                .loop_resource
                .is_some_and(|proof| proof.statement == statement)
                && !reached
            {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            if (no_carry.is_some() || arm_carry.is_some())
                && !reached
                && !self.body.arm_loop_plans.completed_break(statement)
            {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            self.no_carry_boundary(no_carry.as_ref(), span)?;
            self.arm_boundary(arm_carry.as_ref(), span)?;
            if reached {
                self.fresh_loop_boundary(3, span)?;
            }
            let frame = self.loops.pop().expect("while frame pushed above");
            self.leave(mark, span)?;
            self.invariant_while_body_end(invariant.as_ref(), body_block, reached, span)?;
            // An early Return retires pending call loans on its own path. When
            // the body has no continuing or break edge, the condition-false
            // predecessor alone supplies the exit: it still holds these loans.
            if !reached
                && !frame.broken
                && self.body.blocks[finished.0].has_predecessor
                && self.pending_call_loans.is_empty()
                && let Some((loans, short_ranges)) = exit_pending
            {
                self.pending_call_loans = loans;
                self.short_ranges = short_ranges;
            }
            if reached {
                self.loop_receipt_boundary(invariant.as_ref(), 3, span)?;
                let cb = self.cb_backedge(statement, header, span)?;
                let cr = self.cr_backedge(statement, header, span)?;
                let backedge = self.current(span)?;
                self.emit_loop_fallthrough_backedge(frame, span)?;
                self.close_loop_resource_backedge(statement, backedge, header, span)?;
                self.cb_backedge_emitted(cb, span)?;
                self.cr_backedge_emitted(cr, span)?;
            }
        } else {
            let span = self.statement_span(loop_body)?;
            self.unreachable_drop_scopes.push(span);
        }
        // Preserve the original loop source identity for migrated nullable When
        // exits; ordinary loop/receipt layouts and their origins stay untouched.
        let contains_when = self.body.blocks.iter().any(|block| {
            block.terminator.as_ref().is_some_and(|(term, origin)| {
                matches!(term, super::RTerm::NullBranch { when_non_null, .. }
                    if self.body.blocks[when_non_null.0].carry_sibling.is_some())
                    && origin.source_id() == span.source_id()
                    && span.start() <= origin.start()
                    && origin.end() <= span.end()
            })
        });
        if contains_when {
            // Cleanup instructions retain the exact break expression origin, while
            // the outgoing break edge identifies its original While boundary.
            for block in &mut self.body.blocks {
                if let Some((super::RTerm::Goto(target), origin)) = &mut block.terminator
                    && *target == exit
                {
                    *origin = span;
                }
            }
            for block in [header, finished, exit] {
                self.body.blocks[block.0].origin = Some(span);
            }
            if let Some((super::RTerm::Branch { .. }, origin)) =
                &mut self.body.blocks[header.0].terminator
            {
                *origin = span;
            }
        }
        self.temporaries = exit_temporaries;
        let exit_point = UnitDropPoint::LoopExit(statement);
        let facts = self.collect_drops(exit_point);
        if self.body.blocks[finished.0].has_predecessor {
            // The condition-false edge drops here; each break drops on its own path.
            self.active_views = exit_views;
            let mark = self.enter(finished);
            self.leave_unclaimed(mark, span)?;
            self.leave(condition_views, span)?;
            self.emit_drops(&facts)?;
            self.invariant_while_boundary(invariant.as_ref(), span)?;
            self.loop_receipt_boundary(invariant.as_ref(), 4, span)?;
            self.fresh_loop_boundary(4, span)?;
            self.no_carry_boundary(no_carry.as_ref(), span)?;
            self.arm_boundary(arm_carry.as_ref(), span)?;
            self.owner_false_edge(statement, exit, span)?;
            self.conditional_owner_edge(Edge::LoopExit(statement), span)?;
            self.goto(exit, span)?;
        } else {
            self.active_views = self.break_views.remove(&exit).unwrap_or_default();
        }
        self.finish_mixed_nested_break(statement, span)?;
        self.finish_invariant_outer_loop(statement, span)?;
        if !self.body.blocks[exit.0].has_predecessor {
            self.unreachable_drop_points.push(exit_point);
            return Ok(Lowered::Diverged);
        }
        self.finish_drops(&facts);
        let mark = self.enter(exit);
        self.leave_unclaimed(mark, span)?;
        self.invariant_while_boundary(invariant.as_ref(), span)?;
        self.loop_receipt_boundary(invariant.as_ref(), 5, span)?;
        self.fresh_loop_boundary(5, span)?;
        self.no_carry_boundary(no_carry.as_ref(), span)?;
        self.arm_boundary(arm_carry.as_ref(), span)?;
        Ok(Lowered::Unit)
    }
}
