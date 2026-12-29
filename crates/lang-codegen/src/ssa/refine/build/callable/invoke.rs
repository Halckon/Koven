//! Form or preserve a callee before evaluating operands and invoke its concrete ABI.
use super::*;
use crate::ssa::refine::body::RTerm;

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn prepare_callable_callee(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<PreparedCallee>, LoweringError> {
        let Expression::Call { callee, .. } = self.node(expression)?.0 else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let mut root = callee;
        while let (Expression::Group { expression: inner }, _) = self.node(root)? {
            root = inner;
        }
        if let (Expression::Name, callee_span) = self.node(root)?
            && let Ok(symbol) = self.reference(callee_span)
        {
            if let Some(worker) = self.direct_capture_worker.as_ref() {
                let exact = worker.invokes.contains(&self.unit(expression));
                if symbol == worker.formal || exact {
                    if symbol != worker.formal || !exact || root != callee {
                        return Err(error(LoweringErrorKind::MissingFact, span));
                    }
                    return Ok(Some(PreparedCallee::DirectCaptureWorker));
                }
            }
            if let Some(&loan) = self.borrowed.get(&symbol) {
                if let RefineBody::Lambda(thunk) = &self.inputs.body
                    && let Some(target) = thunk
                        .captures
                        .iter()
                        .find(|capture| capture.symbol == symbol)
                        .and_then(|capture| capture.callable_view)
                {
                    let view = self.value(
                        ROp::CallableViewOf { source: loan },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target,
                        },
                        callee_span,
                    )?;
                    return Ok(Some(PreparedCallee::OpenedCapture(view)));
                }
                return Ok(Some(PreparedCallee::View(loan)));
            }
            if let Some(&binding) = self.bindings.get(&symbol) {
                return Ok(Some(PreparedCallee::Value {
                    callable: binding,
                    consumed_callee: None,
                }));
            }
        }
        #[cfg(test)]
        if let Some((field, view_ty)) = self.inputs.direct_field()
            && self.unit(expression) == field.source.invoke
        {
            let (view, loans, reads) =
                self.lend_direct_owned_field(field.source, view_ty, root, span)?;
            self.pending_call_loans.extend(loans.iter().copied());
            return Ok(Some(PreparedCallee::Lent { view, loans, reads }));
        }
        if let Some((view, loans, reads)) = self.lend_stored_function(root, span)? {
            // 实参求值中途退出时，与接收者借用一样由出口归还。
            self.pending_call_loans.extend(loans.iter().copied());
            return Ok(Some(PreparedCallee::Lent { view, loans, reads }));
        }
        let Lowered::Value(slot) = self.expression_inner(callee)? else {
            return Ok(None);
        };
        self.register_temporary(callee, slot)?;
        Ok(Some(PreparedCallee::Value {
            callable: slot,
            consumed_callee: Some(callee),
        }))
    }

    /// Calls a previously evaluated view parameter (`CallableInvokeView`) or callable value
    /// (`CallableInvoke`).
    pub(in crate::ssa::refine::build) fn invoke_prepared_callable(
        &mut self,
        expression: ExpressionId,
        prepared: PreparedCallee,
        arguments: Vec<Slot>,
        return_type: UnitTypeId,
        span: Span,
    ) -> Result<(Lowered, Option<ExpressionId>), LoweringError> {
        let mut lent = None;
        let (op, consumed_callee) = match prepared {
            PreparedCallee::Lent { view, loans, reads } => {
                lent = Some((loans, reads));
                (ROp::CallableInvokeView { view, arguments }, None)
            }
            PreparedCallee::DirectCaptureWorker => {
                let id = self.unit(expression);
                let worker = self
                    .direct_capture_worker
                    .as_mut()
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                if !worker.invokes.contains(&id) {
                    return Err(error(LoweringErrorKind::MissingFact, span));
                }
                worker.emitted.insert(id);
                let mut transported = worker.capture_slots.clone();
                transported.extend(arguments);
                (
                    ROp::DirectCall {
                        callee: worker.thunk,
                        receiver: None,
                        arguments: transported,
                    },
                    None,
                )
            }

            PreparedCallee::OpenedCapture(view) => {
                if !arguments.is_empty() || !self.is_unit(return_type) {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                }
                self.push(
                    ROp::CallableInvokeView { view, arguments },
                    Vec::new(),
                    span,
                )?;
                self.push(ROp::BorrowEnd { loan: view }, Vec::new(), span)?;
                return Ok((Lowered::Unit, None));
            }
            PreparedCallee::View(view) => (ROp::CallableInvokeView { view, arguments }, None),
            PreparedCallee::Value {
                callable,
                consumed_callee,
            } => (
                ROp::CallableInvoke {
                    callable,
                    arguments,
                },
                consumed_callee,
            ),
        };
        let result = if self.is_nothing(return_type) {
            self.push(op, Vec::new(), span)?;
            self.terminate(RTerm::Unreachable, span)?;
            Lowered::Diverged
        } else if self.is_unit(return_type) {
            self.push(op, Vec::new(), span)?;
            Lowered::Unit
        } else {
            Lowered::Value(self.typed_value(op, expression)?)
        };
        if let Some((loans, reads)) = lent
            && result != Lowered::Diverged
        {
            for loan in loans.into_iter().rev() {
                self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
                self.pending_call_loans.retain(|&active| active != loan);
            }
            for read in reads {
                self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
            }
        }
        Ok((result, consumed_callee))
    }
}
