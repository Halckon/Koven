use super::*;

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn lower_range_call(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<(Slot, Slot, Vec<Slot>)>, LoweringError> {
        self.lower_range_call_at(expression, None, span)
    }

    pub(in crate::ssa::refine::build) fn lower_range_call_at(
        &mut self,
        expression: ExpressionId,
        iteration: Option<&lang_frontend::ownership_checking::UnitIterationOwnershipPlan>,
        span: Span,
    ) -> Result<Option<(Slot, Slot, Vec<Slot>)>, LoweringError> {
        self.lower_range_call_in_context(
            expression,
            iteration.map_or(
                SourceOperandContext::Ordinary,
                SourceOperandContext::Iteration,
            ),
            span,
        )
    }

    pub(in crate::ssa::refine::build) fn lower_nested_range_binding(
        &mut self,
        expression: ExpressionId,
        sources: [BorrowSourceLoan<UnitExpressionId>; 3],
        span: Span,
    ) -> Result<Option<(Slot, Slot, Vec<Slot>)>, LoweringError> {
        let result = self.lower_range_call_in_context(
            expression,
            SourceOperandContext::NestedRange(&sources[1..]),
            span,
        )?;
        if result.as_ref().is_some_and(|(_, _, continued)| {
            let [entry, first, second] = continued.as_slice() else {
                return true;
            };
            entry == first || entry == second || first == second
        }) {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        Ok(result)
    }

    pub(super) fn lower_range_call_in_context(
        &mut self,
        expression: ExpressionId,
        context: SourceOperandContext<'_>,
        span: Span,
    ) -> Result<Option<(Slot, Slot, Vec<Slot>)>, LoweringError> {
        let actual = self.ungrouped_expr(expression)?;
        let (Expression::Call { arguments, .. }, call_span) = self.node(actual)? else {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        };
        let call = self.unit(actual);
        let descriptor = self
            .inputs
            .typed
            .call(call)
            .cloned()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let CallableResultSource::Carrier(contract) = descriptor.result_source() else {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        };
        let index = match contract.origin() {
            BorrowReturnOrigin::Parameter(index) => index,
            BorrowReturnOrigin::Receiver => 0,
        };
        let view_ty = self.ssa_type(self.expression_type(actual)?, span)?;
        let Some(&SsaTypeKind::RangeView { source: source_ty }) =
            self.types.ssa_types.get(view_ty.index())
        else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let Some((lowered_args, mut arg_loans, created_loans, view_reads)) = self
            .lower_source_call_arguments(
                call,
                &arguments,
                &descriptor,
                index,
                context,
                call_span,
            )?
        else {
            return Ok(None);
        };
        let source = *lowered_args
            .get(index)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let op = if descriptor.range_construction().is_some() {
            let begin = self.range_index_operand(lowered_args[1], span)?;
            let end = self.range_index_operand(lowered_args[2], span)?;
            ROp::RangeConstruct {
                view: view_ty,
                source,
                begin,
                end,
            }
        } else {
            let site = self
                .inputs
                .source_plan
                .call_site(self.inputs.source_token, call)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let callee = *self
                .inputs
                .function_ids
                .get(site.key())
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            ROp::RangeCall {
                callee,
                arguments: lowered_args,
                source,
            }
        };
        let view = self.body.slot(EntityType::Value(view_ty));
        let protecting = self.body.slot(EntityType::Loan {
            kind: LoanKind::Shared,
            target: source_ty,
        });
        self.push(op, vec![view, protecting], call_span)?;
        let source_arg = match contract.origin() {
            BorrowReturnOrigin::Parameter(i) => descriptor
                .arguments()
                .iter()
                .find(|a| a.parameter_index() == i)
                .and_then(|a| arguments.get(a.argument_index()))
                .map(|a| self.unit(a.value)),
            BorrowReturnOrigin::Receiver => descriptor.receiver().and_then(|r| match r.origin() {
                UnitCallReceiverOrigin::Expression(e) => Some(e),
                UnitCallReceiverOrigin::ImplicitThis(_) => None,
            }),
        };
        let kept = if self.body.slots[source.0].semantic_type() == source_ty {
            source_arg
                .and_then(|a| arg_loans.remove(&a))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut continued = Vec::new();
        for (created, end_span) in created_loans.into_iter().rev() {
            self.pending_call_loans.retain(|&active| active != created);
            if kept.contains(&created) {
                continued.push(created);
            } else {
                self.end_short_call_loan(created, end_span)?;
            }
        }
        continued.reverse();
        if let SourceOperandContext::CarrierReturn { entry, .. } = context
            && (source == entry || continued.as_slice() != [source])
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        for read_expr in view_reads {
            self.drops(UnitDropPoint::AfterExpression(self.unit(read_expr)))?;
        }
        self.drops(UnitDropPoint::CallReturn(call))?;
        Ok(Some((view, protecting, continued)))
    }
}
