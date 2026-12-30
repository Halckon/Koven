use super::{Builder, IndexReceiver, Lowered};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind, SsaTypeId},
    refine::{
        body::{ROp, Slot},
        element_swap::{BorrowedReplace, ElementOperand, SwapOperand},
    },
};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::UnitDropPoint,
    parser::Expression,
    source::Span,
    type_checking::{UnitExpressionId, UnitTypeId},
};

impl Builder<'_, '_> {
    pub(super) fn swap_projected(
        &mut self,
        id: UnitExpressionId,
        operands: Vec<SwapOperand>,
        value_ty: UnitTypeId,
        target: SsaTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let boundary = self.pending_call_loans.len();
        let mut root = None;
        for (index, operand) in operands.into_iter().enumerate() {
            let operand = match operand {
                SwapOperand::Root {
                    symbol,
                    expression,
                    begin,
                } => {
                    if self.inout_loan(symbol).is_some() {
                        self.begin_inout_root(symbol, target, begin)?;
                        continue;
                    }
                    let (owner, _) = self.begin_primitive_root(
                        symbol,
                        value_ty,
                        target,
                        begin,
                        self.span(expression),
                    )?;
                    root = Some((index, owner));
                    continue;
                }
                SwapOperand::Field(field) => {
                    let loan = if let Some(base) = self.inout_loan(field.owner) {
                        self.borrow_exclusive_heap_field(
                            base,
                            field.owner_ty,
                            field.field,
                            target,
                            field.begin,
                        )?
                    } else {
                        self.borrow_inout_field(field, &mut Vec::new())?
                    };
                    self.pending_call_loans.push(loan);
                    continue;
                }
                SwapOperand::ReceiverField(field) => {
                    let base = self
                        .receiver
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, field.begin))?;
                    let loan = self.borrow_exclusive_heap_field(
                        base,
                        field.owner_type,
                        field.field,
                        target,
                        field.begin,
                    )?;
                    self.pending_call_loans.push(loan);
                    continue;
                }
                SwapOperand::Element(element) => element,
            };
            let Some(loan) = self.borrow_exclusive_container_element(operand, target, span)? else {
                return Ok(Lowered::Diverged);
            };
            self.pending_call_loans.push(loan);
        }
        let [left, right] = self.pending_call_loans[boundary..] else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        self.pending_call_loans.truncate(boundary);
        // The mixed operation names its root loan first. Evaluation above still
        // follows source order, so a terminating index commits neither store.
        let (root, loans) = match root {
            Some((0, owner)) => (Some(owner), [left, right]),
            Some((_, owner)) => (Some(owner), [right, left]),
            None => (None, [left, right]),
        };
        self.push(
            ROp::ProjectedSwap { root, loans },
            root.into_iter().collect(),
            span,
        )?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Unit)
    }

    // Evaluate the receiver before the index, as for an ordinary element place.
    // Both swap and ordinary calls use this checked child-loan materializer.
    pub(super) fn borrow_exclusive_container_element(
        &mut self,
        operand: ElementOperand,
        target: SsaTypeId,
        span: Span,
    ) -> Result<Option<Slot>, LoweringError> {
        let owner = self
            .inout_loan(operand.owner)
            .or_else(|| self.bindings.get(&operand.owner).copied())
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let index = self.lower_index_with_receiver(operand.index, &[], IndexReceiver::Other)?;
        let (Some(index), Some(begin)) = (index, operand.begin) else {
            return if index.is_none() && operand.begin.is_none() {
                Ok(None)
            } else {
                Err(error(LoweringErrorKind::InvalidModel, span))
            };
        };
        Ok(Some(
            self.borrow_exclusive_element(owner, index, target, begin)?,
        ))
    }

    pub(super) fn replace_inout_array_element(
        &mut self,
        id: UnitExpressionId,
        operand: ElementOperand,
        replacement: ExpressionId,
        value_ty: UnitTypeId,
        target: SsaTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let boundary = self.pending_call_loans.len();
        let Some(loan) = self.borrow_exclusive_container_element(operand, target, span)? else {
            return Ok(Lowered::Diverged);
        };
        // The first call operand already protects this exact place. A terminal
        // RHS releases the same child through normal pending-call cleanup.
        self.pending_call_loans.push(loan);
        let Some(value) = self.required(replacement)? else {
            return Ok(Lowered::Diverged);
        };
        let value = self.adapt(value, replacement, value_ty)?;
        self.deliver(replacement);
        if self.pending_call_loans.get(boundary..) != Some(&[loan]) {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        let old = self.value(ROp::ReadLoan { loan }, EntityType::Value(target), span)?;
        self.push(ROp::LoanMutate { loan, value }, Vec::new(), span)?;
        self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        self.pending_call_loans.truncate(boundary);
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(old))
    }

    pub(super) fn element_assignment(
        &mut self,
        assignment: ExpressionId,
        target: ExpressionId,
        value: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let mut root_target = target;
        while let (Expression::Group { expression: inner }, _) = self.node(root_target)? {
            root_target = inner;
        }
        let descriptor = self
            .inputs
            .typed
            .element_place(self.unit(root_target))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let receiver = descriptor.receiver();
        let receiver_expr = receiver.expression();
        let Some(address) = self.receiver_address(receiver_expr, span)? else {
            let replaced =
                self.collect_drops(UnitDropPoint::AfterReplacement(self.unit(assignment)));
            self.finish_drops(&replaced);
            return Ok(Lowered::Diverged);
        };
        let is_field = address.0.is_some() || self.inputs.is_field_projection(receiver_expr);
        // 外围循环正借着另一个元素时不能独占整个容器，改为只独占被替换的元素；两个常量下标
        // 不相交由验证器证明。字段容器此时须已由循环独占。
        // 元素之内的容器只独占它所在的元素，不经过这里。
        let beside_held = address.0.is_none() && self.iterates_inside(receiver_expr)?;
        // 判空后的容器须整体取出，同样不能在借着元素时改写。
        if beside_held
            && (is_field && self.held_container(receiver_expr)?.is_none()
                || self
                    .inputs
                    .typed
                    .non_null_use(self.unit(receiver_expr))
                    .is_some())
        {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        let (symbol, inout_array) = if is_field {
            (None, None)
        } else {
            let symbol = self.named_container_symbol(receiver_expr, span)?;
            let parent = if let Some(parent) = self.writable_loan(receiver_expr, symbol)? {
                if self
                    .inputs
                    .inout_mutable_element_formal(self.unit(root_target))
                    != Some(symbol)
                {
                    return Err(error(LoweringErrorKind::MissingFact, span));
                }
                Some(parent)
            } else {
                None
            };
            (Some(symbol), parent)
        };
        let index_expr = descriptor.index().expression();
        let Some(index) = self.lower_index_with_receiver(index_expr, &[], IndexReceiver::Other)?
        else {
            let replaced =
                self.collect_drops(UnitDropPoint::AfterReplacement(self.unit(assignment)));
            self.finish_drops(&replaced);
            return Ok(Lowered::Diverged);
        };
        // RHS calls can change the index binding for either a local or an inout receiver.
        let index = self.snapshot_binding_if_name(index_expr, index)?;
        let Some(replacement) = self.required_element(value)? else {
            let replaced =
                self.collect_drops(UnitDropPoint::AfterReplacement(self.unit(assignment)));
            self.finish_drops(&replaced);
            return Ok(Lowered::Diverged);
        };
        let element_ty = self.c(descriptor.element_type());
        let replacement = self.adapt(replacement, value, element_ty)?;
        self.deliver(value);
        let owned_beside = symbol
            .filter(|_| beside_held && inout_array.is_none())
            .and_then(|symbol| self.bindings.get(&symbol).copied());
        if beside_held && !is_field && inout_array.is_none() && owned_beside.is_none() {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        if is_field || inout_array.is_some() || beside_held {
            // Keep no address across the RHS. Both receiver kinds borrow the
            // final slot only after the replacement value has been delivered.
            let field_loans = if is_field {
                self.projected_receiver_loans(receiver_expr, &address, span)?
            } else {
                Vec::new()
            };
            let parent = field_loans
                .last()
                .map(|owner| owner.loan)
                .or(inout_array)
                .or(owned_beside)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let target = self.ssa_type(element_ty, span)?;
            let loan = self.borrow_exclusive_element(parent, index, target, span)?;
            if self.move_only(element_ty) {
                // Guide 12: exchange commits the new element and consumes the
                // exclusive slot loan before the previous value is destroyed.
                let owner = self.value(
                    ROp::InoutExchange { loan, replacement },
                    EntityType::Value(target),
                    span,
                )?;
                self.push(ROp::Drop { owner }, Vec::new(), span)?;
            } else {
                self.push(
                    ROp::LoanMutate {
                        loan,
                        value: replacement,
                    },
                    Vec::new(),
                    span,
                )?;
                self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
            }
            for field_loan in field_loans.into_iter().rev() {
                self.end_owner_loan(field_loan, span)?;
            }
            if is_field {
                self.drops(UnitDropPoint::AfterExpression(receiver))?;
            }
        } else {
            let symbol = symbol.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let owner = self.mutation_owner(receiver_expr, symbol, span)?;
            self.push(
                ROp::ContainerReplace {
                    owner: owner.slot,
                    index,
                    value: replacement,
                },
                Vec::new(),
                span,
            )?;
            self.finish_mutation(owner, span)?;
        }
        let replaced = self.collect_drops(UnitDropPoint::AfterReplacement(self.unit(assignment)));
        self.finish_drops(&replaced);
        Ok(Lowered::Unit)
    }

    pub(super) fn borrow_exclusive_element(
        &mut self,
        owner: Slot,
        index: Slot,
        target: SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let place = self.value(
            ROp::ContainerElementPlace { owner, index },
            EntityType::Place(target),
            span,
        )?;
        self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Exclusive,
            },
            EntityType::Loan {
                kind: LoanKind::Exclusive,
                target,
            },
            span,
        )
    }

    fn begin_inout_root(
        &mut self,
        symbol: UnitSymbolId,
        target: SsaTypeId,
        span: Span,
    ) -> Result<(), LoweringError> {
        self.end_views_of(symbol, span)?;
        self.forget_narrowing(symbol);
        let source = self
            .inout_loan(symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let loan = self.value(
            ROp::ExclusiveRootReborrow { source },
            EntityType::Loan {
                kind: LoanKind::Exclusive,
                target,
            },
            span,
        )?;
        self.pending_call_loans.push(loan);
        Ok(())
    }

    pub(super) fn replace_borrowed(
        &mut self,
        id: UnitExpressionId,
        place: BorrowedReplace,
        replacement: &lang_frontend::parser::CallArgument,
        value_ty: UnitTypeId,
        target: SsaTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let boundary = self.pending_call_loans.len();
        match place {
            BorrowedReplace::Root { symbol, begin } => {
                self.begin_inout_root(symbol, target, begin)?
            }
            BorrowedReplace::Field(field) => {
                let base = self
                    .inout_loan(field.owner)
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, field.begin))?;
                let loan = self.borrow_exclusive_heap_field(
                    base,
                    field.owner_ty,
                    field.field,
                    target,
                    field.begin,
                )?;
                self.pending_call_loans.push(loan);
            }
        }
        let is_unit = self.is_unit(value_ty);
        let value = match self.expression(replacement.value)? {
            Lowered::Diverged => return Ok(Lowered::Diverged),
            Lowered::Value(value) => value,
            Lowered::Unit if is_unit => self.value(
                ROp::Constant(crate::ssa::model::ScalarConstant::Unit),
                EntityType::Value(target),
                replacement.span,
            )?,
            _ => return Err(error(LoweringErrorKind::MissingFact, replacement.span)),
        };
        let value = self.adapt(value, replacement.value, value_ty)?;
        self.deliver(replacement.value);
        let loan = self
            .pending_call_loans
            .pop()
            .filter(|_| self.pending_call_loans.len() == boundary)
            .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
        let old = self.value(
            ROp::InoutExchange {
                loan,
                replacement: value,
            },
            EntityType::Value(target),
            span,
        )?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(if is_unit {
            Lowered::Unit
        } else {
            Lowered::Value(old)
        })
    }

    pub(super) fn borrow_owned_heap_field(
        &mut self,
        owner: Slot,
        field: usize,
        target: SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let EntityType::Value(owner_type) = self.body.slots[owner.0] else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let payload = *self
            .types
            .heap_payloads
            .get(&owner_type)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let base = self.value(
            ROp::HeapPayloadPlace { owner },
            EntityType::Place(payload),
            span,
        )?;
        let place = self.value(
            ROp::FieldPlace { base, field },
            EntityType::Place(target),
            span,
        )?;
        self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Exclusive,
            },
            EntityType::Loan {
                kind: LoanKind::Exclusive,
                target,
            },
            span,
        )
    }

    pub(super) fn begin_primitive_root(
        &mut self,
        symbol: UnitSymbolId,
        value_ty: UnitTypeId,
        target: SsaTypeId,
        begin: Span,
        span: Span,
    ) -> Result<(Slot, Slot), LoweringError> {
        self.end_views_of(symbol, begin)?;
        self.forget_narrowing(symbol);
        let binding = if self.is_unit(value_ty) {
            self.value(
                ROp::Constant(crate::ssa::model::ScalarConstant::Unit),
                EntityType::Value(target),
                span,
            )?
        } else {
            self.bindings
                .get(&symbol)
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
        };
        if !self.move_only(value_ty) {
            // Separate the addressable root from other copies of the SSA value.
            self.push(ROp::Copy { source: binding }, vec![binding], span)?;
        }
        let place = self.value(
            ROp::RootPlace { owner: binding },
            EntityType::Place(target),
            begin,
        )?;
        let loan = self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Exclusive,
            },
            EntityType::Loan {
                kind: LoanKind::Exclusive,
                target,
            },
            begin,
        )?;
        self.pending_call_loans.push(loan);
        Ok((binding, loan))
    }
}
