//! Materialize and retire the short Range held by an ordinary call argument.
use lang_frontend::{
    ast::ExpressionId,
    parser::Expression,
    source::Span,
    type_checking::{UnitExpressionId, UnitTypeId},
};

use super::{BorrowCallOperand, Builder};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind, SsaTypeId},
    refine::body::{ROp, Slot},
};

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn lower_short_range_argument(
        &mut self,
        expression: ExpressionId,
        parameter: UnitTypeId,
        span: Span,
    ) -> Result<Option<BorrowCallOperand>, LoweringError> {
        let actual = self.ungrouped_expr(expression)?;
        if let (Expression::Name, root_span) = self.node(actual)?
            && let Ok(symbol) = self.reference(root_span)
            && let Some(&view) = self.range_views.get(&symbol)
        {
            let target = self.ssa_type(parameter, span)?;
            let place = self.value(
                ROp::RootPlace { owner: view },
                EntityType::Place(target),
                span,
            )?;
            let loan = self.value(
                ROp::BorrowBegin {
                    place,
                    kind: LoanKind::Shared,
                },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                },
                span,
            )?;
            return Ok(Some((loan, vec![loan], Some(expression))));
        }
        let id = self.unit(actual);
        if !self.inputs.has_range_use(
            id,
            crate::ssa::refine::drop_index::RangeRole::ImmediateSource,
        ) {
            return Ok(None);
        }
        let ty = self.ssa_type(parameter, span)?;
        let Some((view, protecting, continued)) = self.lower_range_call(actual, span)? else {
            return Ok(None);
        };
        let metadata =
            self.attach_short_range_metadata(id, (view, protecting, continued.clone()), ty, span)?;
        let mut loans = continued;
        loans.push(protecting);
        loans.push(metadata);
        Ok(Some((metadata, loans, None)))
    }

    /// Bind metadata to actual lowered Range slots. The caller must already
    /// have obtained these slots through a checked Range acquisition.
    pub(in crate::ssa::refine::build) fn attach_short_range_metadata(
        &mut self,
        id: UnitExpressionId,
        slots: (Slot, Slot, Vec<Slot>),
        ty: SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let view = slots.0;
        self.short_ranges.insert(id, slots);
        let place = self.value(ROp::RootPlace { owner: view }, EntityType::Place(ty), span)?;
        self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: ty,
            },
            span,
        )
    }

    pub(in crate::ssa::refine::build) fn end_short_call_loan(
        &mut self,
        loan: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        let short_view = self.short_ranges.view_protected_by(loan);
        if let Some(view) = short_view {
            self.push(ROp::RangeEnd { view, source: loan }, Vec::new(), span)
        } else {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)
        }
    }

    pub(in crate::ssa::refine::build) fn finish_short_range(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<(), LoweringError> {
        let actual = self.ungrouped_expr(expression)?;
        let id = self.unit(actual);
        let Some((view, protecting, continued)) = self.short_ranges.get(&id).cloned() else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        self.push(
            ROp::RangeEnd {
                view,
                source: protecting,
            },
            Vec::new(),
            span,
        )?;
        for loan in continued.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        Ok(())
    }

    pub(in crate::ssa::refine::build) fn end_pending_call_loans(
        &mut self,
        span: Span,
    ) -> Result<(), LoweringError> {
        for loan in std::mem::take(&mut self.pending_call_loans)
            .into_iter()
            .rev()
        {
            self.end_short_call_loan(loan, span)?;
        }
        Ok(())
    }
}

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn lower_exact_conditional_range_argument(
        &mut self,
        call: UnitExpressionId,
        expression: ExpressionId,
        parameter: UnitTypeId,
        span: Span,
    ) -> Result<Option<BorrowCallOperand>, LoweringError> {
        use lang_frontend::ownership_checking::UnitDropPoint;
        let control = self.unit(expression);
        let Some(carrier) = self.inputs.selected_continuing_range(call, control) else {
            return Ok(None);
        };
        let exit = self
            .inputs
            .checked_between_operand_return(call, control)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let (
            Expression::If {
                condition,
                then_branch,
                else_branch: Some(else_branch),
                ..
            },
            _,
        ) = self.node(expression)?
        else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        if !matches!(self.node(condition)?.0, Expression::Name)
            || self.pending_call_loans.len() != 2
            || !self.active_views.is_empty()
            || !self.pending_views.is_empty()
            || !self.short_ranges.is_empty()
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let left_loans = self.pending_call_loans.clone();
        let temporaries = self.temporaries.clone();
        let [early, normal] = [self.body.block(), self.body.block()];
        self.body.blocks[early.0].origin = Some(self.statement_span(then_branch)?);
        self.body.blocks[normal.0].origin = Some(self.statement_span(else_branch)?);
        self.condition_for_control(condition, early, normal, span)?;
        if !self.body.blocks[early.0].has_predecessor
            || !self.body.blocks[normal.0].has_predecessor
            || !self.pending_views.is_empty()
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }

        let mark = self.enter(early);
        self.drops(UnitDropPoint::BranchEntry { control, branch: 0 })?;
        if self.expression(exit.expression())? != super::super::Lowered::Diverged
            || !self.pending_call_loans.is_empty()
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        self.leave(mark, span)?;
        self.unreachable_drop_points
            .push(UnitDropPoint::BranchExit { control, branch: 0 });

        self.pending_call_loans = left_loans;
        self.temporaries = temporaries;
        let mark = self.enter(normal);
        self.drops(UnitDropPoint::BranchEntry { control, branch: 1 })?;
        let metadata = self
            .lower_short_range_argument(carrier.expression(), parameter, span)?
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        self.leave(mark, span)?;
        self.drops(UnitDropPoint::BranchExit { control, branch: 1 })?;
        // No value phi: the only continuing block carries the real Range metadata loan.
        Ok(Some(metadata))
    }
}

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn lower_conditional_list_argument(
        &mut self,
        outer: UnitExpressionId,
        expression: ExpressionId,
        parameter: UnitTypeId,
        span: Span,
    ) -> Result<Option<(Slot, Vec<Slot>)>, LoweringError> {
        use lang_frontend::ownership_checking::UnitDropPoint;
        let control = self.unit(expression);
        let Some((carrier, exit, actual, source)) =
            self.inputs.selected_continuing_list(outer, control)
        else {
            return Ok(None);
        };
        let (
            Expression::If {
                condition,
                then_branch,
                else_branch: Some(else_branch),
                ..
            },
            _,
        ) = self.node(expression)?
        else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let Some((view, protecting, ancestors)) = self.short_ranges.get(&carrier).cloned() else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let prefix = &self.pending_call_loans;
        if prefix.len() != ancestors.len() + 2
            || !prefix.starts_with(&ancestors)
            || prefix[ancestors.len()] != protecting
            || prefix.last().is_none_or(|metadata| {
                *metadata == view || prefix[..prefix.len() - 1].contains(metadata)
            })
            // The expression index also retains retired descriptors. Only
            // the actual pending prefix may contribute another protector.
            || prefix.iter().any(|&loan| {
                loan != protecting && self.short_ranges.view_protected_by(loan).is_some()
            })
            // A loop-held short Range is not necessarily in call loans.
            || (self.short_ranges.len() != 1
                && self.loops.iter().any(|frame| {
                    frame.seq_for.is_some_and(|seq| seq.range_source.is_some())
                }))
            || !self.active_views.is_empty()
            || !self.pending_views.is_empty()
            || !matches!(
                self.node(exit.expression())?.0,
                Expression::Return { value: None, .. }
            )
            || !matches!(self.node(condition)?.0, Expression::Name)
            || self.c(self.expression_type(actual.expression())?) != self.c(parameter)
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let left = prefix.clone();
        let temporaries = self.temporaries.clone();
        let [early, normal] = [self.body.block(), self.body.block()];
        self.body.blocks[early.0].origin = Some(self.statement_span(then_branch)?);
        self.body.blocks[normal.0].origin = Some(self.statement_span(else_branch)?);
        self.condition_for_control(condition, early, normal, span)?;
        if !self.body.blocks[early.0].has_predecessor
            || !self.body.blocks[normal.0].has_predecessor
            || !self.pending_views.is_empty()
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }

        let mark = self.enter(early);
        self.drops(UnitDropPoint::BranchEntry { control, branch: 0 })?;
        // Ordinary Return drains the exact actual metadata / Range / source prefix
        // before it visits either owner drop. No right expression is evaluated here.
        if self.expression(exit.expression())? != super::super::Lowered::Diverged
            || !self.pending_call_loans.is_empty()
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        self.leave(mark, span)?;
        self.unreachable_drop_points
            .push(UnitDropPoint::BranchExit { control, branch: 0 });

        self.pending_call_loans = left;
        self.temporaries = temporaries;
        let mark = self.enter(normal);
        self.drops(UnitDropPoint::BranchEntry { control, branch: 1 })?;
        let controls = std::collections::BTreeSet::from([
            control.expression().index(),
            exit.expression().index(),
        ]);
        self.body
            .loan_plans
            .enter(outer, control, source, &self.bindings, span)?;
        let (loan, ancestors) = self
            .lower_result_call(
                actual.expression(),
                source,
                span,
                None,
                None,
                Some(&controls),
            )?
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        self.leave(mark, span)?;
        self.drops(UnitDropPoint::BranchExit { control, branch: 1 })?;
        Ok(Some((loan, ancestors)))
    }

    pub(super) fn range_index_operand(
        &mut self,
        slot: Slot,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        match self.body.slots[slot.0] {
            EntityType::Value(_) => Ok(slot),
            EntityType::Loan { target, .. } => self.value(
                ROp::ReadLoan { loan: slot },
                EntityType::Value(target),
                span,
            ),
            EntityType::Place(_) => Err(error(LoweringErrorKind::InvalidModel, span)),
        }
    }
}
