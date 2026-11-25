//! Lower each guarded borrowed callback with its own concrete environment.
use super::*;
use lang_frontend::{
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, UnitCallbackCleanup, UnitCallbackTerminal,
        UnitClosureCaptureSource, UnitIterationCleanupAction as Action, UnitLoanTarget,
    },
    type_checking::UnitCallTarget,
};

impl Builder<'_, '_> {
    pub(super) fn lower_callback_prefix(
        &mut self,
        expression: ExpressionId,
        receipt: &UnitCallbackCleanup,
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
            || self.unit(integer.value) != scalar
            || self.unit(self.ungrouped_expr(callback.value)?) != split
            || !self.is_unit(self.expression_type(expression)?)
            || !self.is_unit(self.inputs.return_type)
            || !self.active_views.is_empty()
            || !self.pending_views.is_empty()
            || !self.pending_call_loans.is_empty()
            || !self.loops.is_empty()
            || receipt.view().call() != call
            || receipt.view().kind() != lang_frontend::ownership_checking::LoanKind::Shared
            || receipt.view().argument() != first
            || receipt.view().target() != &UnitLoanTarget::Temporary(first)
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
        let scalar_id = self.ungrouped_expr(scalar.expression())?;
        let (
            Expression::If {
                condition: second_condition,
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
        if !matches!(self.node(no)?.0, Expression::Literal(_))
            || match exit {
                Some(exit) => {
                    self.unit(yes) != exit
                        || !matches!(self.node(yes)?.0, Expression::Return { value: None, .. })
                }
                None => !matches!(self.node(yes)?.0, Expression::Literal(_)),
            }
        {
            return Err(missing());
        }

        let descriptor = self.inputs.typed.call(call).ok_or_else(missing)?;
        let [callback_type, integer_type] = descriptor.arguments() else {
            return Err(missing());
        };
        if !matches!(
            descriptor.target(),
            UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
        ) || descriptor.aborts()
            || descriptor.receiver().is_some()
            || callback_type.mode() != ParameterMode::Borrow
            || callback_type.parameter_index() != 0
            || integer_type.mode() == ParameterMode::Inout
            || integer_type.parameter_index() != 1
        {
            return Err(missing());
        }
        let (integer_mode, integer_type) = (integer_type.mode(), integer_type.parameter_type());
        let view = *self
            .inputs
            .views
            .get(&self.c(callback_type.parameter_type()))
            .ok_or_else(missing)?;
        let callee = *self
            .inputs
            .source_plan
            .call_site(self.inputs.source_token, call)
            .and_then(|site| site.dispatch_key())
            .and_then(|key| self.inputs.function_ids.get(key))
            .ok_or_else(missing)?;

        let arms = receipt.arms();
        if arms[0].0 == arms[1].0 || arms[0].1 == arms[1].1 {
            return Err(missing());
        }
        let (normal, early) = receipt.terminals();
        let normal_point = UnitDropPoint::CallReturn(call);
        let retires = self.callback_terminal_rows(receipt, normal, normal_point, span)?;
        let early_rows = match (early, exit) {
            (Some(terminal), Some(exit)) => self.callback_terminal_rows(
                receipt,
                terminal,
                UnitDropPoint::ControlTransfer(exit),
                span,
            )?,
            (None, None) => Vec::new(),
            _ => return Err(missing()),
        };
        let entry = |control, branch| UnitDropPoint::BranchEntry { control, branch };
        let leave = |control, branch| UnitDropPoint::BranchExit { control, branch };
        let scalar_control = self.unit(scalar_id);
        for point in [
            UnitDropPoint::AfterExpression(self.unit(second_condition)),
            UnitDropPoint::AfterExpression(self.unit(yes)),
            UnitDropPoint::AfterExpression(self.unit(no)),
            UnitDropPoint::AfterExpression(scalar),
            entry(scalar_control, 0),
            entry(scalar_control, 1),
            leave(scalar_control, 0),
            leave(scalar_control, 1),
        ] {
            if !self.collect_drops(point).is_empty() {
                return Err(missing());
            }
        }
        // Both physical early paths cover this one generic row, which may not
        // reach ordinary return emission (there is no joined callable slot).
        self.finish_drops(&early_rows);
        let branches = [self.body.block(), self.body.block()];
        let join = self.body.block();
        self.condition_for_control(condition, branches[0], branches[1], split_span)?;
        for (index, ((formation, source), branch)) in arms.into_iter().zip(branches).enumerate() {
            let mark = self.enter(branch);
            let statement = [then_branch, other][index];
            if self.unit(self.single_control_tail(statement, span)?) != formation
                || formation.source_unit() != call.source_unit()
                || !self.collect_drops(entry(split, index)).is_empty()
            {
                return Err(missing());
            }
            let instance = self.inputs.callables.get(&formation).ok_or_else(missing)?;
            if !matches!(instance.captures.as_slice(), [capture]
                if capture.mode == ClosureCaptureMode::Shared && capture.effect == ClosureCaptureEffect::Borrow
                    && capture.symbol == source)
            {
                return Err(missing());
            }
            let backing = *self.bindings.get(&source).ok_or_else(missing)?;
            let rows = self.collect_drops(leave(split, index));
            let expected = &receipt.branch_exits()[index];
            if rows.len() != 2
                || !rows
                    .iter()
                    .zip(expected)
                    .all(|((index, _, _), row)| self.inputs.exact_drop_ordinal(row) == Some(*index))
            {
                return Err(missing());
            }
            let mut skipped = rows
                .iter()
                .copied()
                .filter(|(_, target, _)| *target == UnitDropTarget::Named(arms[1 - index].1));
            let (Some(unselected), None) = (skipped.next(), skipped.next()) else {
                return Err(missing());
            };
            let (lent, loans, _) = self.callable_argument(formation.expression(), view, span)?;
            let environment = *self.temporaries.get(&formation).ok_or_else(missing)?;
            if !matches!(loans.as_slice(), [_, view] if *view == lent) {
                return Err(missing());
            }
            self.emit_drops(&[unselected])?;
            self.finish_drops(&rows);

            let value = if exit.is_some() {
                let transfer = self.body.block();
                let dispatch = self.body.block();
                self.condition_for_control(second_condition, transfer, dispatch, scalar_span)?;
                let transfer_mark = self.enter(transfer);
                self.retire_callback(&loans, environment, source, backing, span)?;
                self.leave(transfer_mark, span)?;
                self.return_expression(yes, None, self.span(yes))?;
                let dispatch_mark = self.enter(dispatch);
                let value = self.required(no)?.ok_or_else(missing)?;
                self.leave(dispatch_mark, span)?;
                value
            } else {
                self.required(scalar.expression())?.ok_or_else(missing)?
            };
            let (value, separate_loan) = match integer_mode {
                ParameterMode::Borrow => {
                    let loan = self.named_argument_loan(
                        call,
                        scalar.expression(),
                        value,
                        integer_type,
                        scalar_span,
                        span,
                    )?;
                    (loan, Some(loan))
                }
                ParameterMode::Value => (
                    self.adapt(value, scalar.expression(), self.c(integer_type))?,
                    None,
                ),
                ParameterMode::Inout => return Err(missing()),
            };
            self.push(
                ROp::DirectCall {
                    callee,
                    receiver: None,
                    arguments: vec![lent, value],
                },
                Vec::new(),
                span,
            )?;
            if let Some(loan) = separate_loan {
                self.end_short_call_loan(loan, span)?
            }
            self.retire_callback(&loans, environment, source, backing, span)?;
            self.temporaries.remove(&formation);
            self.leave(mark, span)?;
            self.goto(join, span)?;
        }
        let mark = self.enter(join);
        self.leave_unclaimed(mark, span)?;
        self.finish_drops(&retires);
        Ok(Lowered::Unit)
    }

    fn retire_callback(
        &mut self,
        loans: &[Slot],
        environment: Slot,
        source: UnitSymbolId,
        backing: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        for &loan in loans.iter().rev() {
            self.end_short_call_loan(loan, span)?;
        }
        self.sync_dead();
        if !self.dead.insert(source) {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        self.push(ROp::Drop { owner: environment }, Vec::new(), span)?;
        self.push(ROp::Drop { owner: backing }, Vec::new(), span)
    }

    fn callback_terminal_rows(
        &self,
        receipt: &UnitCallbackCleanup,
        terminal: &UnitCallbackTerminal,
        point: UnitDropPoint,
        span: Span,
    ) -> Result<Vec<(usize, UnitDropTarget, Span)>, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let (_, _, first, _, _) = receipt.points();
        let flat = terminal.flat_drop();
        let ordinal = self.inputs.exact_drop_ordinal(&flat).ok_or_else(missing)?;
        let rows = self.collect_drops(point);
        if flat.point() != point
            || flat.target() != UnitDropTarget::Temporary(first)
            || !matches!(rows.as_slice(), [(actual, _, _)] if *actual == ordinal)
        {
            return Err(missing());
        }
        for (index, ((formation, source), actions)) in receipt
            .arms()
            .into_iter()
            .zip(terminal.actions())
            .enumerate()
        {
            let [
                Action::EndCallLoan(view),
                Action::EndCaptureLoan {
                    closure,
                    source: UnitClosureCaptureSource::Symbol(root),
                },
                Action::Drop(environment),
                Action::Drop(backing),
            ] = actions
            else {
                return Err(missing());
            };
            let source_drop = receipt.branch_exits()[index]
                .iter()
                .find(|row| row.target() == UnitDropTarget::Named(source))
                .ok_or_else(missing)?;
            if view != receipt.view()
                || *closure != formation
                || *root != source
                || environment.point() != point
                || environment.target() != UnitDropTarget::Temporary(formation)
                || environment.value_origin() != self.node(formation.expression())?.1
                || backing.point() != point
                || backing.target() != source_drop.target()
                || backing.value_origin() != source_drop.value_origin()
            {
                return Err(missing());
            }
        }
        Ok(rows)
    }
}
