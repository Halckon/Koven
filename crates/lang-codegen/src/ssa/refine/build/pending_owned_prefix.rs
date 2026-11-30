//! A checked two-arm prefix transports exactly one owning concrete callable.
use super::*;
use lang_frontend::{
    ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode, UnitPendingOwnedCallable},
    type_checking::UnitCallTarget,
};

impl Builder<'_, '_> {
    pub(super) fn lower_pending_owned_prefix(
        &mut self,
        expression: ExpressionId,
        receipt: &UnitPendingOwnedCallable,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let (call, split, first, scalar, exit) = receipt.points();
        let (Expression::Call { arguments, .. }, _) = self.node(expression)? else {
            return Err(missing());
        };
        let [callback, integer] = arguments.as_slice() else {
            return Err(missing());
        };
        if self.unit(expression) != call
            || self.unit(callback.value) != first
            || self.unit(self.ungrouped_expr(callback.value)?) != split
            || self.unit(integer.value) != scalar
            || !self.is_unit(self.expression_type(expression)?)
            || !self.is_unit(self.inputs.return_type)
            || !self.active_views.is_empty()
            || !self.pending_views.is_empty()
            || !self.pending_call_loans.is_empty()
            || !self.loops.is_empty()
        {
            return Err(missing());
        }
        let descriptor = self.inputs.typed.call(call).ok_or_else(missing)?;
        let [callback_type, integer_type] = descriptor.arguments() else {
            return Err(missing());
        };
        if descriptor.target() != UnitCallTarget::Declaration(receipt.target())
            || descriptor.receiver().is_some()
            || descriptor.aborts()
            || callback_type.mode() != ParameterMode::Value
            || (
                callback_type.argument_index(),
                callback_type.parameter_index(),
            ) != (0, 0)
            || integer_type.mode() != ParameterMode::Borrow
            || (
                integer_type.argument_index(),
                integer_type.parameter_index(),
            ) != (1, 1)
        {
            return Err(missing());
        }
        let integer_type = integer_type.parameter_type();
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
        let scalar_id = self.ungrouped_expr(scalar.expression())?;
        let (
            Expression::If {
                condition: early,
                then_branch: yes,
                else_branch: Some(no),
                ..
            },
            scalar_span,
        ) = self.node(scalar_id)?
        else {
            return Err(missing());
        };
        let yes = self.single_control_tail(yes, span)?;
        let no = self.single_control_tail(no, span)?;
        if self.unit(yes) != exit
            || !matches!(self.node(yes)?.0, Expression::Return { value: None, .. })
            || !matches!(self.node(no)?.0, Expression::Literal(_))
        {
            return Err(missing());
        }
        let source_arms = receipt.arms();
        let Some(planned_arms) = self
            .inputs
            .source_plan
            .pending_owned_arms(self.inputs.source_token, call)
        else {
            return Err(missing());
        };
        let activate = |i: usize| {
            let arm = &planned_arms[i];
            (arm.formation() == source_arms[i].0
                && self.inputs.source_plan.is_pending_owned_instance(arm.key()))
            .then(|| self.inputs.function_ids.get(arm.key()).copied())
            .flatten()
            .ok_or_else(missing)
        };
        let targets = [activate(0)?, activate(1)?];
        if targets[0] == targets[1] {
            return Err(missing());
        }

        let exit_point = UnitDropPoint::ControlTransfer(exit);
        let actual = self.collect_drops(exit_point);
        let flat = receipt.early_drop();
        if flat.point() != exit_point
            || flat.target() != UnitDropTarget::Temporary(first)
            || !matches!(actual.as_slice(), [(ordinal, _, _)] if self.inputs.exact_drop_ordinal(flat) == Some(*ordinal))
            || !self
                .collect_drops(UnitDropPoint::CallReturn(call))
                .is_empty()
        {
            return Err(missing());
        }
        let scalar_control = self.unit(scalar_id);
        for cut in [
            UnitDropPoint::AfterExpression(self.unit(early)),
            UnitDropPoint::AfterExpression(self.unit(yes)),
            UnitDropPoint::AfterExpression(self.unit(no)),
            UnitDropPoint::AfterExpression(scalar),
            UnitDropPoint::BranchEntry {
                control: scalar_control,
                branch: 0,
            },
            UnitDropPoint::BranchEntry {
                control: scalar_control,
                branch: 1,
            },
            UnitDropPoint::BranchExit {
                control: scalar_control,
                branch: 0,
            },
            UnitDropPoint::BranchExit {
                control: scalar_control,
                branch: 1,
            },
        ] {
            if !self.collect_drops(cut).is_empty() {
                return Err(missing());
            }
        }
        // The same abstract cleanup is realized once on each alternative,
        // with the actual selected closure Value; no generic joined temporary.
        self.finish_drops(&actual);
        let branches = [self.body.block(), self.body.block()];
        let join = self.body.block();
        self.condition_for_control(condition, branches[0], branches[1], split_span)?;
        for (side, ((formation, selected), block)) in
            source_arms.into_iter().zip(branches).enumerate()
        {
            let mark = self.enter(block);
            if self.unit(self.single_control_tail([then_branch, other][side], span)?) != formation
                || !self
                    .collect_drops(UnitDropPoint::BranchEntry {
                        control: split,
                        branch: side,
                    })
                    .is_empty()
            {
                return Err(missing());
            }
            let concrete = self.inputs.callables.get(&formation).ok_or_else(missing)?;
            if !matches!(concrete.captures.as_slice(), [capture] if capture.symbol == selected
                && capture.mode == ClosureCaptureMode::Owned && capture.effect == ClosureCaptureEffect::Move
                && capture.captured_view.is_none())
            {
                return Err(missing());
            }
            let environment =
                self.form_callable(formation.expression(), self.span(formation.expression()))?;
            let rows = self.collect_drops(UnitDropPoint::BranchExit {
                control: split,
                branch: side,
            });
            let skipped = source_arms[1 - side].1;
            if !matches!(rows.as_slice(), [(_, UnitDropTarget::Named(actual), _)] if *actual == skipped)
            {
                return Err(missing());
            }
            self.emit_drops(&rows)?;
            self.finish_drops(&rows);
            let [transfer, dispatch] = [self.body.block(), self.body.block()];
            self.condition_for_control(early, transfer, dispatch, scalar_span)?;
            let on_return = self.enter(transfer);
            self.push(ROp::Drop { owner: environment }, vec![], self.span(yes))?;
            self.leave(on_return, span)?;
            self.return_expression(yes, None, self.span(yes))?;
            let on_call = self.enter(dispatch);
            let value = self.required(no)?.ok_or_else(missing)?;
            self.leave(on_call, span)?;
            let loan = self.named_argument_loan(
                call,
                scalar.expression(),
                value,
                integer_type,
                scalar_span,
                span,
            )?;
            self.push(
                ROp::DirectCall {
                    callee: targets[side],
                    receiver: None,
                    arguments: vec![environment, loan],
                },
                vec![],
                span,
            )?;
            self.end_short_call_loan(loan, span)?;
            self.temporaries.remove(&formation);
            self.leave(mark, span)?;
            self.goto(join, span)?;
        }
        let mark = self.enter(join);
        self.leave_unclaimed(mark, span)?;
        Ok(Lowered::Unit)
    }
}
