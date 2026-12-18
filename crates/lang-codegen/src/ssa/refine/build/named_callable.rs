//! A selected named closure stays concrete across the one scalar argument.
//! The two physical instances never enter a common value join.
use super::*;
use lang_frontend::{
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource,
        UnitIterationCleanupAction as Action, UnitNamedCallableCleanup,
    },
    parser::{Expression, Statement},
    type_checking::UnitCallTarget,
};

impl Builder<'_, '_> {
    pub(super) fn lower_named_callable(
        &mut self,
        expression: ExpressionId,
        receipt: &UnitNamedCallableCleanup,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let (call, split, argument, exit) = receipt.points();
        let (
            Expression::Call {
                callee, arguments, ..
            },
            _,
        ) = self.node(expression)?
        else {
            return Err(missing());
        };
        let [arg] = arguments.as_slice() else {
            return Err(missing());
        };
        if self.unit(expression) != call
            || self.unit(self.ungrouped_expr(callee)?) != split
            || self.unit(arg.value) != argument
            || !self.is_unit(self.expression_type(expression)?)
            || !self.is_unit(self.inputs.return_type)
            || !self.active_views.is_empty()
            || !self.pending_views.is_empty()
            || !self.pending_call_loans.is_empty()
            || !self.loops.is_empty()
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
        let arg_id = self.ungrouped_expr(argument.expression())?;
        let (
            Expression::If {
                condition: early,
                then_branch: returning,
                else_branch: Some(normal),
                ..
            },
            arg_span,
        ) = self.node(arg_id)?
        else {
            return Err(missing());
        };
        let return_expr = self.single_control_tail(returning, span)?;
        let normal_expr = self.single_control_tail(normal, span)?;
        if !matches!(self.node(normal_expr)?.0, Expression::Literal(_))
            || match exit {
                Some(exit) => {
                    self.unit(return_expr) != exit
                        || !matches!(
                            self.node(return_expr)?.0,
                            Expression::Return { value: None, .. }
                        )
                }
                None => !matches!(self.node(return_expr)?.0, Expression::Literal(_)),
            }
        {
            return Err(missing());
        }

        // These argument points are generated twice, but reached only once.
        // Do not duplicate or hijack unrelated ordinary cleanup at any of them.
        let entry = |control, branch| UnitDropPoint::BranchEntry { control, branch };
        let leave = |control, branch| UnitDropPoint::BranchExit { control, branch };
        let normal_point = UnitDropPoint::CallReturn(call);
        let return_point = exit.map(UnitDropPoint::ControlTransfer);
        let arg_control = self.unit(arg_id);
        for point in [
            normal_point,
            UnitDropPoint::AfterExpression(self.unit(early)),
            UnitDropPoint::AfterExpression(self.unit(normal_expr)),
            UnitDropPoint::AfterExpression(self.unit(return_expr)),
            UnitDropPoint::AfterExpression(argument),
            entry(arg_control, 0),
            entry(arg_control, 1),
            leave(arg_control, 0),
            leave(arg_control, 1),
        ]
        .into_iter()
        .chain(return_point)
        {
            if !self.collect_drops(point).is_empty() {
                return Err(missing());
            }
        }

        let descriptor = self.inputs.typed.call(call).ok_or_else(missing)?;
        let [parameter] = descriptor.arguments() else {
            return Err(missing());
        };
        let (mode, parameter_type) = (parameter.mode(), parameter.parameter_type());
        if descriptor.target() != UnitCallTarget::FunctionValue
            || descriptor.receiver().is_some()
            || descriptor.aborts()
            || parameter.argument_index() != 0
            || mode == ParameterMode::Inout
        {
            return Err(missing());
        }
        let branches = [self.body.block(), self.body.block()];
        let join = self.body.block();
        self.condition_for_control(condition, branches[0], branches[1], split_span)?;
        for (index, ((arm, branch), statement)) in receipt
            .arms()
            .iter()
            .zip(branches)
            .zip([then_branch, other])
            .enumerate()
        {
            let mark = self.enter(branch);
            let (binding, formation, source) = arm.identities();
            let (skipped, _, skipped_source) = receipt.arms()[1 - index].identities();
            let selected_leaf = self.single_control_tail(statement, span)?;
            let (Expression::Name, leaf_span) = self.node(selected_leaf)? else {
                return Err(missing());
            };
            let owner = *self.bindings.get(&binding).ok_or_else(missing)?;
            let backing = *self.bindings.get(&source).ok_or_else(missing)?;
            let instance = self.inputs.callables.get(&formation).ok_or_else(missing)?;
            let flat = arm.stale_backing();
            let anchor = self.inputs.exact_drop_ordinal(&flat).ok_or_else(missing)?;
            let exit_rows = self.collect_drops(leave(split, index));
            let enter_rows = self.collect_drops(entry(split, index));
            let (normal_actions, early_actions) = arm.actions();
            if self.reference(leaf_span)? != binding
                || owner == backing
                || binding == skipped
                || source == skipped_source
                || formation.source_unit() != call.source_unit()
                || self.body.slots[owner.0] != EntityType::Value(instance.callable)
                || !matches!(instance.captures.as_slice(), [capture]
                    if capture.mode == ClosureCaptureMode::Shared
                        && capture.effect == ClosureCaptureEffect::Borrow && capture.symbol == source)
                || flat.target() != UnitDropTarget::Named(source)
                || flat.point() != leave(split, index)
                || !matches!(exit_rows.as_slice(), [(ordinal, _, _)] if *ordinal == anchor)
                || !matches!(enter_rows.as_slice(), [(_, a, _), (_, b, _)]
                    if (*a, *b) == (UnitDropTarget::Named(skipped), UnitDropTarget::Named(skipped_source)))
                || !named_actions_match(normal_actions, normal_point, binding, formation, flat)
                || match (early_actions, return_point) {
                    (None, None) => false,
                    (Some(early_actions), Some(return_point)) => {
                        !named_actions_match(early_actions, return_point, binding, formation, flat)
                            || !matches!(normal_actions[1], Action::Drop(drop)
                            if matches!(early_actions[1], Action::Drop(early_drop)
                                if early_drop.value_origin() == drop.value_origin()))
                    }
                    _ => true,
                }
            {
                return Err(missing());
            }
            self.drops(entry(split, index))?;
            let (operand_expr, dispatch_mark) = if exit.is_some() {
                let transfer_block = self.body.block();
                let dispatch_block = self.body.block();
                self.condition_for_control(early, transfer_block, dispatch_block, arg_span)?;

                let transfer_mark = self.enter(transfer_block);
                self.retire_named_callable(binding, owner, source, backing, span)?;
                self.leave(transfer_mark, span)?;
                self.return_expression(return_expr, None, self.span(return_expr))?;

                (normal_expr, Some(self.enter(dispatch_block)))
            } else {
                (argument.expression(), None)
            };
            let Some(value) = self.required(operand_expr)? else {
                return Err(missing());
            };
            let (operand, loan) = match mode {
                ParameterMode::Borrow => {
                    let loan = self.named_argument_loan(
                        call,
                        argument.expression(),
                        value,
                        parameter_type,
                        arg_span,
                        span,
                    )?;
                    (loan, Some(loan))
                }
                ParameterMode::Value => (
                    self.adapt(value, operand_expr, self.c(parameter_type))?,
                    None,
                ),
                ParameterMode::Inout => return Err(missing()),
            };
            self.push(
                ROp::CallableInvoke {
                    callable: owner,
                    arguments: vec![operand],
                },
                Vec::new(),
                span,
            )?;
            if let Some(loan) = loan {
                self.end_short_call_loan(loan, span)?;
            }
            self.retire_named_callable(binding, owner, source, backing, span)?;
            self.finish_drops(&exit_rows);
            if let Some(dispatch_mark) = dispatch_mark {
                self.leave(dispatch_mark, span)?;
            }
            self.leave(mark, span)?;
            self.goto(join, span)?;
        }
        let mark = self.enter(join);
        self.leave_unclaimed(mark, span)?;
        Ok(Lowered::Unit)
    }

    pub(super) fn retire_named_callable(
        &mut self,
        binding: UnitSymbolId,
        owner: Slot,
        source: UnitSymbolId,
        backing: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        self.sync_dead();
        if !self.dead.insert(binding) || !self.dead.insert(source) {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        // A concrete environment Drop ends its actual shared capture loan in
        // SSA. Never emit a second end on the capture operand.
        self.push(ROp::Drop { owner }, Vec::new(), span)?;
        self.push(ROp::Drop { owner: backing }, Vec::new(), span)
    }

    pub(super) fn single_control_tail(
        &self,
        statement: StatementId,
        span: Span,
    ) -> Result<ExpressionId, LoweringError> {
        let statements = self.inputs.parsed.ast().statements();
        let get = |id| {
            statements
                .get(id)
                .map_err(|_| error(LoweringErrorKind::MissingFact, span))
        };
        let node = get(statement)?;
        let node = match node.payload() {
            Statement::ControlBody { elements } => {
                let [only] = elements.as_slice() else {
                    return Err(error(LoweringErrorKind::MissingFact, span));
                };
                get(*only)?
            }
            _ => node,
        };
        let Statement::Expression { expression } = node.payload() else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        self.ungrouped_expr(*expression)
    }
}

fn named_actions_match(
    actions: &[Action; 3],
    point: UnitDropPoint,
    binding: UnitSymbolId,
    formation: UnitExpressionId,
    flat: lang_frontend::ownership_checking::UnitDropFact,
) -> bool {
    matches!(actions, [Action::EndCaptureLoan {
        closure, source: UnitClosureCaptureSource::Symbol(source)
    }, Action::Drop(environment), Action::Drop(backing)]
        if *closure == formation
            && backing.target() == UnitDropTarget::Named(*source)
            && environment.target() == UnitDropTarget::Named(binding)
            && environment.point() == point
            && backing.point() == point
            && backing.target() == flat.target()
            && backing.value_origin() == flat.value_origin())
}
