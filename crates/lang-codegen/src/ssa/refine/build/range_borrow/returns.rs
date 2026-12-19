//! Borrow-return and carrier-return lowering in the refined CFG.
use super::*;
use crate::ssa::refine::body::BlockRef;

impl Builder<'_, '_> {
    // Ordinary forwarding cannot return its source loan across an argument branch yet.
    // Gotos on the single execution path can be coalesced by the emitter.
    pub(super) fn require_straight_line_result_arguments(
        &self,
        mut block: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        let exit = self.current(span)?;
        for _ in 0..self.body.blocks.len() {
            if block == exit {
                return Ok(());
            }
            let current = &self.body.blocks[block.0];
            let (terminator, split_span) = current
                .terminator
                .as_ref()
                .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
            match terminator {
                RTerm::Goto(next) if !current.folded_condition => block = *next,
                _ => return Err(error(LoweringErrorKind::UnsupportedNode, *split_span)),
            }
        }
        Err(error(LoweringErrorKind::InvalidModel, span))
    }

    pub(in crate::ssa::refine::build) fn lower_borrow_return(
        &mut self,
        control_expr: ExpressionId,
        value_expr: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let return_id = self.unit(control_expr);
        let value_id = self.unit(value_expr);
        let actual = self.ungrouped_expr(value_expr)?;
        let id = self.unit(actual);
        if self.inputs.abandoned_borrow_result_call(id) {
            if self.expression(value_expr)? != Lowered::Diverged {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            self.unreachable_drop_points
                .push(UnitDropPoint::ControlTransfer(return_id));
            return Ok(Lowered::Diverged);
        }
        if let Some(prepared) = self.inputs.exact_indexed_borrow_producer(id) {
            let root = prepared.root();
            let (address, intermediate, leaf) = prepared.ordered_projection();
            if self.named_container_symbol(address.receiver().expression(), span)? != root {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
            let entry = *self
                .borrowed
                .get(&root)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let Some(parent) =
                self.checked_indexed_field_parent(entry, address, intermediate, leaf, span)?
            else {
                return Ok(Lowered::Diverged);
            };
            let target = self.ssa_type(self.c(leaf.ty()), span)?;
            let loan = self.value(
                ROp::SharedHeapFieldLoan {
                    base: parent.receiver(),
                    field: parent.field,
                },
                EntityType::Loan {
                    kind: crate::ssa::model::LoanKind::Shared,
                    target,
                },
                span,
            )?;
            // The verifier follows this descendant back to the actual entry
            // loan. Ending either intermediate before return breaks that path.
            self.end_enclosing_index_receiver_loans(span)?;
            self.finish_return_drops(UnitDropPoint::ControlTransfer(return_id), span)?;
            self.terminate(RTerm::BorrowReturn { loan }, span)?;
            return Ok(Lowered::Diverged);
        }
        let block = self.current(span)?;
        self.body
            .branch_plans
            .enter(return_id, value_id, block, &self.borrowed, span)?;
        self.body
            .nested_plans
            .enter(return_id, value_id, block, &self.borrowed, span)?;
        self.body
            .bounded_plans
            .enter(return_id, value_id, block, &self.borrowed, span)?;
        self.body
            .single_plans
            .enter(return_id, value_id, block, &self.borrowed, span)?;
        self.body
            .multi_plans
            .enter(return_id, value_id, block, &self.borrowed, span)?;
        self.body
            .forward_plans
            .enter(return_id, value_id, &self.borrowed, span)?;
        let entry = if self.inputs.receiver.is_some() {
            None
        } else {
            self.inputs
                .borrow_return
                .and_then(|index| self.inputs.parameters.get(index))
                .copied()
        };
        let indexed_entry = entry.and_then(|entry| {
            self.inputs
                .drop_index?
                .nullable_entry_returns()?
                .for_return(return_id, value_id, entry)
        });
        let has_indexed_origin = indexed_entry.is_some();
        if !has_indexed_origin {
            let fact = self
                .inputs
                .borrow_return_origin(return_id, value_id)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let valid_origin = matches!(fact.origin(), UnitLoanTarget::Place(_))
                || (matches!(fact.origin(), UnitLoanTarget::This(_))
                    && self
                        .inputs
                        .receiver
                        .is_some_and(|receiver| receiver.mode == ParameterMode::Borrow));
            if !valid_origin {
                return Err(error(LoweringErrorKind::UnsupportedNode, span));
            }
        }
        let (payload, node_span) = self.node(actual)?;
        let (loan, forwards_entry) = match payload {
            Expression::Name | Expression::This | Expression::Member { .. } => {
                let mut created = Vec::new();
                let Some(loan) = self.clone_field_loan(actual, &mut created, span)? else {
                    return Ok(Lowered::Diverged);
                };
                (loan, false)
            }
            Expression::Index { .. } => {
                let target = self.ssa_type(self.expression_type(actual)?, node_span)?;
                let place = if let Some(desc) = self.inputs.typed.element_place(id) {
                    let recv = self.ungrouped_expr(desc.receiver().expression())?;
                    let symbol = self.reference(self.span(recv))?;
                    let owner = *self
                        .borrowed
                        .get(&symbol)
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, node_span))?;
                    let Some(index) = self.required(desc.index().expression())? else {
                        return Ok(Lowered::Diverged);
                    };
                    self.value(
                        ROp::ContainerElementPlace { owner, index },
                        EntityType::Place(target),
                        node_span,
                    )?
                } else if let Some(desc) = self.inputs.typed.range_element_place(id) {
                    let recv = self.ungrouped_expr(desc.receiver().expression())?;
                    let symbol = self.reference(self.span(recv))?;
                    let view = *self
                        .borrowed
                        .get(&symbol)
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, node_span))?;
                    let Some(index) = self.required(desc.index().expression())? else {
                        return Ok(Lowered::Diverged);
                    };
                    self.value(
                        ROp::RangeElementPlace { view, index },
                        EntityType::Place(target),
                        node_span,
                    )?
                } else {
                    return Err(error(LoweringErrorKind::UnsupportedNode, node_span));
                };
                let loan = self.value(
                    ROp::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target,
                    },
                    node_span,
                )?;
                (loan, false)
            }
            Expression::Call { .. } => {
                let indexed_source = indexed_entry.flatten();
                let forwarded_entry = indexed_source.or_else(|| {
                    entry.and_then(|entry| {
                        crate::ssa::provider::borrow_result::forwards_string_entry(
                            self.inputs.parsed,
                            self.inputs.names,
                            self.inputs.typed,
                            self.inputs.owned,
                            id,
                            entry,
                        )
                    })
                });
                let source = forwarded_entry
                    .or_else(|| self.inputs.forwarded_source(id).copied())
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, node_span))?;
                let entry_loan = if forwarded_entry.is_some() {
                    Some(
                        entry
                            .and_then(|symbol| self.borrowed.get(&symbol).copied())
                            .ok_or_else(|| error(LoweringErrorKind::MissingFact, node_span))?,
                    )
                } else {
                    None
                };
                let Some((loan, _)) =
                    self.lower_result_call(actual, source, node_span, None, entry_loan, None)?
                else {
                    return Ok(Lowered::Diverged);
                };
                (loan, forwarded_entry.is_some())
            }
            _ => return Err(error(LoweringErrorKind::UnsupportedNode, node_span)),
        };
        self.end_enclosing_index_receiver_loans(span)?;
        let point = UnitDropPoint::ControlTransfer(return_id);
        if forwards_entry
            || entry.and_then(|source| self.borrowed.get(&source)) == Some(&loan)
            || self.receiver == Some(loan)
        {
            self.finish_return_drops(point, span)?;
        } else {
            self.drops(point)?;
        }
        self.terminate(RTerm::BorrowReturn { loan }, span)?;
        Ok(Lowered::Diverged)
    }

    pub(in crate::ssa::refine::build) fn lower_carrier_return(
        &mut self,
        control_expr: ExpressionId,
        value_expr: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let return_id = self.unit(control_expr);
        let actual = self.ungrouped_expr(value_expr)?;
        let receipt = self.inputs.inline_carrier_return(self.unit(actual));
        let lowered = if let Some(receipt) = receipt {
            let entry = self
                .borrowed
                .get(&receipt.entry)
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            if self.body.parameters.as_slice() != [entry]
                || !matches!(
                    self.body.slots.get(entry.0),
                    Some(EntityType::Loan {
                        kind: LoanKind::Shared,
                        ..
                    })
                )
            {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            self.lower_range_call_in_context(
                actual,
                SourceOperandContext::CarrierReturn {
                    upstream: receipt.upstream,
                    entry,
                },
                span,
            )?
        } else {
            self.lower_range_call(actual, span)?
        };
        let Some((view, source, created)) = lowered else {
            return Ok(Lowered::Diverged);
        };
        if receipt.is_none() && !created.is_empty() {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        self.end_enclosing_index_receiver_loans(span)?;
        self.drops(UnitDropPoint::ControlTransfer(return_id))?;
        self.terminate(RTerm::RangeReturn { view, source }, span)?;
        Ok(Lowered::Diverged)
    }
}
