//! An admitted immediate computed callee can call and retire each concrete arm before
//! merging Unit. Neither concrete callable nor its borrow crosses the join.
use super::*;
use lang_frontend::{
    ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode, UnitComputedCalleeCleanup},
    parser::Expression,
};

impl Builder<'_, '_> {
    pub(super) fn lower_computed_callee(
        &mut self,
        expression: ExpressionId,
        receipt: &UnitComputedCalleeCleanup,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let (call, split) = receipt.points();
        let (
            Expression::Call {
                callee, arguments, ..
            },
            _,
        ) = self.node(expression)?
        else {
            return Err(missing());
        };
        if self.unit(expression) != call
            || !arguments.is_empty()
            || self.unit(self.ungrouped_expr(callee)?) != split
            || !self.is_unit(self.expression_type(expression)?)
        {
            return Err(missing());
        }
        let (
            Expression::If {
                condition,
                then_branch,
                else_branch: Some(other),
                ..
            },
            split_span,
        ) = self.node(split.expression())?
        else {
            return Err(missing());
        };
        let [left, right] = receipt.arms();
        if left.identities().0 == right.identities().0
            || left.identities().1 == right.identities().1
        {
            return Err(missing());
        }

        let first = self.body.block();
        let second = self.body.block();
        let join = self.body.block();
        self.body.blocks[first.0].origin = Some(self.statement_span(then_branch)?);
        self.body.blocks[second.0].origin = Some(self.statement_span(other)?);
        self.condition_for_control(condition, first, second, split_span)?;
        for (branch, (block, arm)) in [(first, left), (second, right)].into_iter().enumerate() {
            let mark = self.enter(block);
            let (formation, source) = arm.identities();
            let (early, at_return) = arm.drops();
            let exit = UnitDropPoint::BranchExit {
                control: split,
                branch,
            };
            let callable = self.inputs.callables.get(&formation).ok_or_else(missing)?;
            if !matches!(callable.captures.as_slice(), [capture]
                if capture.mode == ClosureCaptureMode::Shared && capture.effect == ClosureCaptureEffect::Borrow
                    && capture.symbol == source)
                || formation.source_unit() != call.source_unit()
                || source.source_unit() != call.source_unit()
                || early.point() != exit
                || early.target() != UnitDropTarget::Named(source)
                || at_return.point() != UnitDropPoint::CallReturn(call)
                || at_return.target() != UnitDropTarget::Temporary(formation)
            {
                return Err(missing());
            }
            let anchor = self.inputs.exact_drop_ordinal(&early).ok_or_else(missing)?;
            if self.consumed_drops.contains(&anchor) || !self.bindings.contains_key(&source) {
                return Err(missing());
            }
            let formation_span = self.node(formation.expression())?.1;
            if at_return.value_origin() != formation_span {
                return Err(missing());
            }
            let owner = self.form_callable(formation.expression(), formation_span)?;
            self.push(
                ROp::CallableInvoke {
                    callable: owner,
                    arguments: Vec::new(),
                },
                Vec::new(),
                span,
            )?;
            // Drop releases the actual environment's one capture loan. Both original
            // branch-exit roots retain their original relative cleanup order afterward.
            self.push(ROp::Drop { owner }, Vec::new(), span)?;
            self.temporaries.remove(&formation);
            self.drops(exit)?;
            if !self.consumed_drops.contains(&anchor) {
                return Err(missing());
            }
            self.leave(mark, span)?;
            self.goto(join, span)?;
        }
        let mark = self.enter(join);
        self.leave_unclaimed(mark, span)?;
        self.drops(UnitDropPoint::CallReturn(call))?;
        Ok(Lowered::Unit)
    }
}
