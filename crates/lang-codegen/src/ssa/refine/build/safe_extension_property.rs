//! 安全调用可信扩展属性（`r?.prop`）的 refined CFG 构建。
//!
//! receiver 仅求值一次；可空 receiver 经 `NullBranch` 分流，非空边通过 proof `view`
//! 以 Borrow 实参调用扩展属性 getter 并包装为可空结果，空边交付 `null`，汇合后统一释放
//! `CallReturn` 与 receiver 析构点。不可空 receiver 直接借用调用并包装为可空。
use super::*;
use crate::ssa::model::LoanKind;

impl Builder<'_, '_> {
    pub(super) fn safe_extension_property(
        &mut self,
        expression: ExpressionId,
        receiver: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let call = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .call(call)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
            .clone();
        let receiver_desc = descriptor
            .receiver()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let key = self
            .inputs
            .source_plan
            .call_site(self.inputs.source_token, call)
            .and_then(|site| site.dispatch_key())
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let callee = self
            .inputs
            .function_ids
            .get(key)
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;

        let receiver_ty = self.expression_type(receiver)?;
        let inner_ty = self.c(receiver_desc.ty());
        let non_null = receiver_ty == inner_ty;
        let inner_ssa = self.ssa_type(inner_ty, span)?;
        let getter_return_ssa = self.ssa_type(self.c(descriptor.return_type()), span)?;
        let result_ssa = self.ssa_type(self.expression_type(expression)?, span)?;

        let root = self.ungrouped_expr(receiver)?;
        let narrowed_loan = if non_null && self.move_only(receiver_ty) {
            self.narrowed_view(root)?
        } else {
            None
        };
        let borrowed_loan = match self.node(root)? {
            (Expression::Name, name_span) if self.move_only(receiver_ty) => {
                let symbol = self.reference(name_span)?;
                self.borrowed.get(&symbol).copied()
            }
            _ => None,
        };
        let owner = if let Some(loan) = narrowed_loan.or(borrowed_loan) {
            loan
        } else {
            match self.expression_inner(receiver)? {
                Lowered::Value(slot) => {
                    self.register_temporary(receiver, slot)?;
                    slot
                }
                Lowered::Diverged => {
                    self.unreachable_drop_points.extend([
                        UnitDropPoint::AfterExpression(self.unit(receiver)),
                        UnitDropPoint::CallReturn(call),
                    ]);
                    return Ok(Lowered::Diverged);
                }
                Lowered::Unit => return Err(error(LoweringErrorKind::InvalidModel, span)),
            }
        };

        if non_null {
            let (loan, created) = match self.body.slots[owner.0] {
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    ..
                } => (owner, false),
                EntityType::Value(_) => {
                    let place =
                        self.value(ROp::RootPlace { owner }, EntityType::Place(inner_ssa), span)?;
                    let loan = self.value(
                        ROp::BorrowBegin {
                            place,
                            kind: LoanKind::Shared,
                        },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target: inner_ssa,
                        },
                        span,
                    )?;
                    (loan, true)
                }
                EntityType::Loan { .. } | EntityType::Place(_) => {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                }
            };
            let raw = self.value(
                ROp::DirectCall {
                    callee,
                    receiver: None,
                    arguments: vec![loan],
                },
                EntityType::Value(getter_return_ssa),
                span,
            )?;
            if created {
                self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
            }
            let wrapped = self.wrap_safe_result(raw, getter_return_ssa, result_ssa, span)?;
            self.drops(UnitDropPoint::CallReturn(call))?;
            self.drops(UnitDropPoint::AfterExpression(self.unit(receiver)))?;
            return Ok(Lowered::Value(wrapped));
        }

        let result = self.body.slot(EntityType::Value(result_ssa));
        let present = self.body.block();
        let absent = self.body.block();
        let join = self.body.block();
        let view = self.body.slot(EntityType::Loan {
            kind: LoanKind::Shared,
            target: inner_ssa,
        });
        self.body.blocks[present.0].view = Some(view);
        self.terminate(
            RTerm::NullBranch {
                owner,
                when_null: absent,
                when_non_null: present,
            },
            span,
        )?;

        self.enter(present);
        let raw = self.value(
            ROp::DirectCall {
                callee,
                receiver: None,
                arguments: vec![view],
            },
            EntityType::Value(getter_return_ssa),
            span,
        )?;
        self.push(ROp::BorrowEnd { loan: view }, Vec::new(), span)?;
        let wrapped = self.wrap_safe_result(raw, getter_return_ssa, result_ssa, span)?;
        self.push(ROp::Alias { source: wrapped }, vec![result], span)?;
        self.goto(join, span)?;

        self.enter(absent);
        let null = self.value(
            ROp::NullableNull {
                nullable: result_ssa,
            },
            EntityType::Value(result_ssa),
            span,
        )?;
        self.push(ROp::Alias { source: null }, vec![result], span)?;
        self.goto(join, span)?;

        self.enter(join);
        self.drops(UnitDropPoint::CallReturn(call))?;
        self.drops(UnitDropPoint::AfterExpression(self.unit(receiver)))?;
        Ok(Lowered::Value(result))
    }
}
