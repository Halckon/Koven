//! Lower the single continuing entry-scalar operand of a sealed member call.
use super::*;
use crate::ssa::model::LoanKind;

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn lower_member_entry_scalar_argument(
        &mut self,
        call: UnitExpressionId,
        expression: ExpressionId,
        parameter: UnitTypeId,
        span: Span,
    ) -> Result<Option<Slot>, LoweringError> {
        if !matches!(self.node(expression)?.0, Expression::If { .. }) {
            return Ok(None);
        }
        let Some(entry) = self
            .inputs
            .receiver_normal_member_borrow(call)
            .and_then(|proof| proof.entry_scalar)
            .filter(|entry| entry.control == self.unit(expression))
        else {
            return Ok(None);
        };
        let (scalar, leaf) = (entry.symbol, entry.leaf);
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let (
            Expression::If {
                condition,
                then_branch,
                else_branch: Some(otherwise),
                ..
            },
            _,
        ) = self.node(expression)?
        else {
            return Err(missing());
        };
        let exit = entry.exit.expression();
        let target = self.ssa_type(self.c(parameter), span)?;
        let shared = EntityType::Loan {
            kind: LoanKind::Shared,
            target,
        };
        let parent = *self.borrowed.get(&scalar).ok_or_else(missing)?;
        if self.body.slots[parent.0] != shared
            || self.pending_call_loans.len() != 3
            || self.pending_call_loans.contains(&parent)
            || !self.active_views.is_empty()
            || !self.pending_views.is_empty()
            || !self.short_ranges.is_empty()
        {
            return Err(missing());
        }
        let prefix = self.pending_call_loans.clone();
        let temporaries = self.temporaries.clone();
        let control = self.unit(expression);
        let [early, normal] = [self.body.block(), self.body.block()];
        self.body.blocks[early.0].origin = Some(self.statement_span(then_branch)?);
        self.body.blocks[normal.0].origin = Some(self.statement_span(otherwise)?);
        self.condition_for_control(condition, early, normal, span)?;
        if !self.body.blocks[early.0].has_predecessor
            || !self.body.blocks[normal.0].has_predecessor
            || !self.pending_views.is_empty()
        {
            return Err(missing());
        }

        let mark = self.enter(early);
        self.drops(UnitDropPoint::BranchEntry { control, branch: 0 })?;
        if self.expression(exit)? != Lowered::Diverged || !self.pending_call_loans.is_empty() {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        self.leave(mark, span)?;
        self.unreachable_drop_points
            .push(UnitDropPoint::BranchExit { control, branch: 0 });

        self.pending_call_loans = prefix;
        self.temporaries = temporaries;
        let mark = self.enter(normal);
        self.drops(UnitDropPoint::BranchEntry { control, branch: 1 })?;
        let actual = *self.borrowed.get(&scalar).ok_or_else(missing)?;
        if actual != parent || self.body.slots[actual.0] != shared {
            return Err(missing());
        }
        let loan = self.value(
            ROp::SharedReborrow { source: actual },
            shared,
            self.span(leaf.expression()),
        )?;
        self.leave(mark, span)?;
        self.drops(UnitDropPoint::BranchExit { control, branch: 1 })?;
        Ok(Some(loan))
    }
}
