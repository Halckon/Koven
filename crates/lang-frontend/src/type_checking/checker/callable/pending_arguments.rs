//! Ordinary call recovery follows source evaluation order, including prechecks.
use super::*;

impl Checker<'_> {
    pub(in crate::type_checking::checker) fn call_operand_recovery(
        &self,
        mut expression: ExpressionId,
        ty: TypeId,
    ) -> Option<CallRecovery> {
        let recovery_for_type = |ty| {
            if self.is_error(ty) {
                Some(CallRecovery::Rejected)
            } else if self.is_deferred(ty) {
                Some(CallRecovery::Pending)
            } else {
                None
            }
        };
        let fallback = loop {
            if let Some(&recovery) = self.call_recoveries.get(&expression.index()) {
                return Some(recovery);
            }
            if let Some(fallback) = recovery_for_type(ty) {
                break fallback;
            }
            if self.call_recoveries.is_empty() {
                return None;
            }
            // A provisional concrete type can pass through a transparent group.
            let Expression::Group { expression: inner } =
                self.ast().expressions().get(expression).ok()?.payload()
            else {
                return None;
            };
            expression = *inner;
        };
        let mut operands = vec![(expression, fallback)];
        let mut recovery = None;
        while let Some((operand, fallback)) = operands.pop() {
            if let Some(&known) = self.call_recoveries.get(&operand.index()) {
                recovery = recovery.max(Some(known));
            } else {
                let children = match self
                    .ast()
                    .expressions()
                    .get(operand)
                    .ok()
                    .map(|node| node.payload())
                {
                    Some(
                        Expression::Group { expression }
                        | Expression::Member {
                            receiver: expression,
                            ..
                        },
                    ) => [Some(*expression), None],
                    Some(Expression::Index { receiver, index }) => [Some(*receiver), Some(*index)],
                    _ => [None, None],
                };
                let before = operands.len();
                // A concrete operand has no recovery to forward. Keep the
                // projection's own result when neither checked input supplies one.
                operands.extend(children.into_iter().flatten().filter_map(|child| {
                    let child_recovery = recovery_for_type(self.expression_types[child.index()]?)?;
                    // A merely deferred input cannot explain a diagnosed
                    // projection error. An Error input may itself wrap Pending.
                    (child_recovery >= fallback).then_some((child, child_recovery))
                }));
                if operands.len() == before {
                    recovery = recovery.max(Some(fallback));
                }
            }
            if recovery == Some(CallRecovery::Rejected) {
                break;
            }
        }
        recovery
    }

    pub(in crate::type_checking::checker) fn rejected_expected_type(
        &mut self,
        expression: ExpressionId,
    ) -> TypeId {
        if self.call_recoveries.get(&expression.index()) == Some(&CallRecovery::Pending) {
            self.call_recoveries
                .insert(expression.index(), CallRecovery::Rejected);
        }
        self.error_type()
    }

    pub(super) fn pending_call_receiver_exit(
        &self,
        callee: ExpressionId,
    ) -> Result<bool, TypeCheckingError> {
        if let Expression::Member { receiver, .. } = self.ast().expressions().get(callee)?.payload()
            && !self.pending_checked_exit(*receiver)
        {
            return Ok(false);
        }
        Ok(self.pending_checked_exit(callee))
    }

    pub(super) fn ordinary_call_receiver_exit(
        &self,
        callee: ExpressionId,
    ) -> Result<bool, TypeCheckingError> {
        if let Expression::Member { receiver, .. } = self.ast().expressions().get(callee)?.payload()
            && self
                .iteration_recovery
                .ordinary_abrupt_expressions
                .contains(&receiver.index())
        {
            return Ok(false);
        }
        Ok(!self
            .iteration_recovery
            .ordinary_abrupt_expressions
            .contains(&callee.index()))
    }

    pub(in crate::type_checking::checker) fn note_deferred_argument_entry(
        &mut self,
        argument: ExpressionId,
    ) {
        let recovery = &mut self.iteration_recovery;
        recovery
            .deferred_argument_entries
            .entry(argument.index())
            .or_insert_with(|| recovery.bindings.clone());
    }

    pub(super) fn check_pending_untyped_arguments(
        &mut self,
        callee: ExpressionId,
        arguments: &[CallArgument],
    ) -> Result<bool, TypeCheckingError> {
        let mut ordinary = self.ordinary_call_receiver_exit(callee)?;
        let mut reachable = self.pending_call_receiver_exit(callee)?;
        for argument in arguments {
            self.check_operand_flow(argument.value, None, None, &mut ordinary, &mut reachable)?;
        }
        Ok(ordinary)
    }

    pub(super) fn check_deferred_arguments(
        &mut self,
        callee: ExpressionId,
        arguments: &[CallArgument],
    ) -> Result<bool, TypeCheckingError> {
        self.check_expression(callee, None, None)?;
        self.check_pending_untyped_arguments(callee, arguments)
    }

    pub(super) fn note_pending_call_exit(
        &mut self,
        expression: ExpressionId,
        callee: ExpressionId,
        arguments: &[CallArgument],
    ) -> Result<(), TypeCheckingError> {
        let mut reachable = self.pending_call_receiver_exit(callee)?;
        // Safe-call arguments are conditional on a non-null receiver.
        if !matches!(
            self.ast().expressions().get(callee)?.payload(),
            Expression::Member { safe: true, .. }
        ) {
            for argument in arguments {
                reachable &= self.pending_checked_exit(argument.value);
            }
        }
        self.note_pending_exit(expression, reachable);
        Ok(())
    }

    pub(super) fn finish_unique_call(
        &mut self,
        expression: ExpressionId,
        callee: ExpressionId,
        arguments: &[CallArgument],
        candidate: CallCandidate,
        mapping: Vec<usize>,
    ) -> Result<ExprCheck, TypeCheckingError> {
        let mut valid = true;
        let mut deferred = false;
        let mut rejected = false;
        let mut reaches_argument = self.pending_call_receiver_exit(callee)?;
        let mut ordinary_falls_through = self.ordinary_call_receiver_exit(callee)?;
        for (argument_index, argument) in arguments.iter().enumerate() {
            let parameter = &candidate.parameters[mapping[argument_index]];
            let was_checked = self.expression_types[argument.value.index()].is_some();
            let result = self.check_operand_flow(
                argument.value,
                Some(parameter.ty),
                parameter.span,
                &mut ordinary_falls_through,
                &mut reaches_argument,
            )?;
            let recovery = self.call_operand_recovery(argument.value, result.ty);
            valid &= !self.is_error(result.ty);
            deferred |= recovery.is_some() && !self.is_error(result.ty);
            rejected |= recovery == Some(CallRecovery::Rejected);
            if (was_checked || parameter.mode == ParameterMode::Inout)
                && !self.is_error(result.ty)
                && !self.is_deferred(result.ty)
                && !self.call_parameter_matches(argument.value, result.ty, parameter)
            {
                self.mismatch(
                    self.ast().expressions().get(argument.value)?.span(),
                    parameter.span,
                    result.ty,
                    parameter.ty,
                )?;
                valid = false;
                rejected = true;
            }
            if !deferred
                && matches!(argument.mode_marker, Some(ParameterModeMarker::Inout(_)))
                && (self.expression_categories[argument.value.index()] != ExpressionCategory::Place
                    || self.is_mutable_element_place(argument.value) == Some(false))
            {
                self.emit_mapping_error(MappingError::Mode {
                    primary: argument
                        .mode_marker
                        .map(parameter_mode_span)
                        .unwrap_or(argument.span),
                    parameter: parameter.span,
                })?;
                valid = false;
                rejected = true;
            }
        }
        if deferred || !valid {
            self.note_pending_exit(expression, reaches_argument);
            let recovery = if rejected {
                CallRecovery::Rejected
            } else {
                CallRecovery::Pending
            };
            self.call_recoveries.insert(expression.index(), recovery);
            return Ok(ExprCheck {
                ty: if deferred {
                    self.deferred(DeferredReason::Call)
                } else {
                    self.error_type()
                },
                falls_through: ordinary_falls_through,
            });
        }
        self.record_call(
            expression,
            callee,
            arguments,
            candidate,
            mapping,
            ordinary_falls_through,
        )
    }
}
