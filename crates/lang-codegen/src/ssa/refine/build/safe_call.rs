//! 安全方法调用（`r?.method(args...)`）的 refined CFG 构建。
//!
//! receiver 仅求值一次；可空 receiver 经 `NullBranch` 分流，非空边在 `present` 内求值
//! 实参（真正短路）并以 proof `view` 调用方法，包装结果为可空并清理实参临时值；空边直接
//! 交付 `null`；汇合块统一释放 `CallReturn` 剩余析构与 receiver 析构点。
use super::*;
use crate::ssa::model::{LoanKind, ScalarConstant};
use lang_frontend::{
    parser::CallArgument,
    type_checking::{UnitCallDescriptor, UnitCallTarget},
};

impl Builder<'_, '_> {
    pub(super) fn safe_call(
        &mut self,
        expression: ExpressionId,
        receiver: ExpressionId,
        arguments: &[CallArgument],
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let call = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .call(call)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
            .clone();
        if descriptor.arguments().len() != arguments.len() {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        let receiver_desc = descriptor
            .receiver()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let receiver_concrete = self.inputs.concrete(receiver_desc.ty());
        if let Some((operand, builtin)) = crate::ssa::lowering_support::builtin_display_call(
            self.inputs.typed,
            &descriptor,
            receiver_concrete,
        ) {
            if operand.source_unit() != self.inputs.source_unit {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
            return self.safe_builtin_display_call(
                call,
                operand.expression(),
                receiver_desc.ty(),
                builtin,
                expression,
                span,
            );
        }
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
        let is_extension = match descriptor.target() {
            UnitCallTarget::Declaration(id) => self
                .inputs
                .typed
                .signatures()
                .declaration(id)
                .and_then(|signature| signature.callable())
                .is_some_and(|callable| {
                    callable.range_extension().is_some() || callable.trusted_extension().is_some()
                }),
            _ => false,
        };

        let receiver_ty = self.expression_type(receiver)?;
        let inner_ty = self.c(receiver_desc.ty());
        let non_null = receiver_ty == inner_ty;
        let inner_ssa = self.ssa_type(inner_ty, span)?;
        let return_ty = self.c(descriptor.return_type());
        let result_ssa = self.ssa_type(self.expression_type(expression)?, span)?;

        let root = self.ungrouped_expr(receiver)?;
        let narrowed_receiver = if non_null {
            self.narrowed_view(receiver)?
        } else {
            None
        };
        let mut receiver_field_loans = Vec::new();
        let mut receiver_field_reads = Vec::new();
        let borrowed_loan = if narrowed_receiver.is_some() {
            narrowed_receiver
        } else if self.move_only(receiver_ty)
            && let Some((rc_root, _)) = self.inputs.rc_value_access(root)
        {
            let (loan, created, reads) = self.rc_payload_loan(rc_root, span)?;
            self.pending_call_loans.extend(&created);
            receiver_field_loans = created;
            receiver_field_reads = reads;
            Some(loan)
        } else if self.move_only(receiver_ty)
            && self
                .inputs
                .typed
                .aggregate_projection(self.unit(root))
                .is_some_and(|projection| {
                    projection.kind()
                        == lang_frontend::type_checking::UnitAggregateProjectionKind::Field
                })
        {
            let (loan, created, reads) = self.field_projection_loan(root, span)?;
            self.pending_call_loans.extend(&created);
            receiver_field_loans = created;
            receiver_field_reads = reads;
            Some(loan)
        } else if self.move_only(receiver_ty)
            && let Some((loan, created, reads)) =
                self.borrowed_container_element_loan(receiver, receiver_ty, span)?
        {
            self.pending_call_loans.extend(&created);
            receiver_field_loans = created;
            receiver_field_reads = reads;
            // receiver 自身的析构点由 `safe_receiver_drops` 统一处理。
            receiver_field_reads.retain(|read| *read != receiver);
            Some(loan)
        } else {
            match self.node(root)? {
                (Expression::Name, name_span) if self.move_only(receiver_ty) => {
                    let symbol = self.reference(name_span)?;
                    self.borrowed.get(&symbol).copied()
                }
                _ => None,
            }
        };
        let owner = if let Some(loan) = borrowed_loan {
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
                    for arg in arguments {
                        self.unreachable_drop_scopes.push(self.span(arg.value));
                    }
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
                    self.pending_call_loans.push(loan);
                    (loan, true)
                }
                EntityType::Loan { .. } | EntityType::Place(_) => {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                }
            };
            let Some((wrapped, view_reads)) = self.lower_safe_call_body(
                call,
                callee,
                is_extension,
                loan,
                &descriptor,
                arguments,
                return_ty,
                result_ssa,
                span,
            )?
            else {
                self.unreachable_drop_points.extend([
                    UnitDropPoint::CallReturn(call),
                    UnitDropPoint::AfterExpression(self.unit(receiver)),
                ]);
                return Ok(Lowered::Diverged);
            };
            if created {
                self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
                self.pending_call_loans.retain(|&active| active != loan);
            }
            for loan in receiver_field_loans.into_iter().rev() {
                self.end_short_call_loan(loan, span)?;
                self.pending_call_loans.retain(|&active| active != loan);
            }
            self.drops(UnitDropPoint::CallReturn(call))?;
            self.safe_receiver_drops(receiver)?;
            for read in receiver_field_reads {
                self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
            }
            for arg in view_reads {
                self.drops(UnitDropPoint::AfterExpression(self.unit(arg)))?;
            }
            return Ok(Lowered::Value(wrapped));
        }

        // `inout` 形参只读重借一次，两条边汇合后归还。
        let (owner, reborrow) = self.shared_test_source(owner, span)?;
        self.pending_call_loans.extend(reborrow);
        receiver_field_loans.extend(reborrow);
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

        let outer_pending_loans = self.pending_call_loans.clone();
        let outer_views = self.active_views.clone();
        let dead_before_present = self.dead.clone();
        self.enter(present);
        self.pending_call_loans.push(view);
        let present_outcome = self.lower_safe_call_body(
            call,
            callee,
            is_extension,
            view,
            &descriptor,
            arguments,
            return_ty,
            result_ssa,
            span,
        )?;
        let receiver_unit = self.unit(receiver);
        let receiver_root_unit = self.unit(root);
        let mut present_view_reads = Vec::new();
        let mut newly_dead_in_present = Vec::new();
        let present_falls_through = present_outcome.is_some();
        if let Some((wrapped, view_reads)) = present_outcome {
            present_view_reads = view_reads;
            self.push(ROp::BorrowEnd { loan: view }, Vec::new(), span)?;
            let arg_temp_drops: Vec<_> = self
                .collect_drops(UnitDropPoint::CallReturn(call))
                .into_iter()
                .filter(|(_, target, _)| {
                    matches!(
                        target,
                        UnitDropTarget::Temporary(expr)
                            if *expr != receiver_unit && *expr != receiver_root_unit
                    )
                })
                .collect();
            if !arg_temp_drops.is_empty() {
                self.emit_drops(&arg_temp_drops)?;
                self.finish_drops(&arg_temp_drops);
            }
            self.sync_dead();
            newly_dead_in_present = self
                .dead
                .iter()
                .copied()
                .filter(|symbol| {
                    !dead_before_present.contains(symbol)
                        && self.bindings.contains_key(symbol)
                        && self
                            .symbol_type(*symbol)
                            .is_some_and(|ty| self.move_only(ty))
                })
                .collect();
            self.push(ROp::Alias { source: wrapped }, vec![result], span)?;
            self.end_new_views(&outer_views, span)?;
            self.goto(join, span)?;
        } else {
            // `present` 已提前发散：本边未触发的实参临时值析构不会再到达。
            let skipped_arg_temps: Vec<_> = self
                .collect_drops(UnitDropPoint::CallReturn(call))
                .into_iter()
                .filter(|(_, target, _)| {
                    matches!(
                        target,
                        UnitDropTarget::Temporary(expr)
                            if *expr != receiver_unit && *expr != receiver_root_unit
                    )
                })
                .collect();
            self.finish_drops(&skipped_arg_temps);
            self.dead = dead_before_present;
        }
        self.pending_call_loans = outer_pending_loans;
        // 实参改写已判空的对象会消费它的视图，汇合后只保留两条边都还持有的。
        let joined_views = if present_falls_through {
            self.active_views.clone()
        } else {
            outer_views.clone()
        };
        self.active_views = outer_views;

        self.enter(absent);
        // 若 `present` 分支内对短路求值实参所引用的外层 MoveOnly 具名绑定执行了最后一次使用析构，
        // 空边跳过了这些实参，必须在 `absent` 补齐同样的析构以保持汇合点所有权状态对称。
        for symbol in newly_dead_in_present {
            if let Some(&slot) = self.bindings.get(&symbol) {
                self.end_views_of(symbol, span)?;
                self.push(ROp::Drop { owner: slot }, Vec::new(), span)?;
            }
        }
        let null = self.value(
            ROp::NullableNull {
                nullable: result_ssa,
            },
            EntityType::Value(result_ssa),
            span,
        )?;
        self.push(ROp::Alias { source: null }, vec![result], span)?;
        self.end_new_views(&joined_views, span)?;
        self.goto(join, span)?;

        self.enter(join);
        for loan in receiver_field_loans.into_iter().rev() {
            self.end_short_call_loan(loan, span)?;
            self.pending_call_loans.retain(|&active| active != loan);
        }
        self.drops(UnitDropPoint::CallReturn(call))?;
        self.safe_receiver_drops(receiver)?;
        for read in receiver_field_reads {
            self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
        }
        for arg in present_view_reads {
            self.drops(UnitDropPoint::AfterExpression(self.unit(arg)))?;
        }
        Ok(Lowered::Value(result))
    }

    #[allow(clippy::too_many_arguments)]
    fn lower_safe_call_body(
        &mut self,
        call: UnitExpressionId,
        callee: crate::ssa::model::FunctionId,
        is_extension: bool,
        receiver_loan: Slot,
        descriptor: &UnitCallDescriptor,
        arguments: &[CallArgument],
        return_ty: UnitTypeId,
        result_ssa: SsaTypeId,
        span: Span,
    ) -> Result<Option<(Slot, Vec<ExpressionId>)>, LoweringError> {
        let mut sorted_args: Vec<_> = descriptor.arguments().iter().collect();
        sorted_args.sort_by_key(|arg| arg.argument_index());
        let mut lowered_slots: Vec<Option<Slot>> = vec![None; sorted_args.len()];
        let mut arg_loans = Vec::new();
        let mut view_reads = Vec::new();
        let mut delivered = Vec::new();
        let mut arg_iter = sorted_args.into_iter();
        while let Some(arg) = arg_iter.next() {
            let call_arg = arguments
                .get(arg.argument_index())
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let value_expr = call_arg.value;
            let call_arg_span = call_arg.span;
            let param_ty = self.c(arg.parameter_type());
            if self
                .inputs
                .typed
                .expression_falls_through(self.unit(value_expr))
                == Some(false)
            {
                if self.expression(value_expr)? != Lowered::Diverged {
                    return Err(error(LoweringErrorKind::InvalidModel, call_arg_span));
                }
                for skipped in arg_iter {
                    if let Some(skipped_arg) = arguments.get(skipped.argument_index()) {
                        self.unreachable_drop_scopes
                            .push(self.span(skipped_arg.value));
                    }
                }
                return Ok(None);
            }
            match arg.mode() {
                ParameterMode::Value => {
                    let saved_expected = self.expected_nullable;
                    if matches!(
                        self.inputs.typed.types().get(param_ty),
                        Some(UnitTypeKind::Nullable(_))
                    ) {
                        self.expected_nullable = self.ssa_type(param_ty, call_arg_span).ok();
                    } else {
                        self.expected_nullable = None;
                    }
                    let evaluated = if self.is_unit(param_ty) {
                        self.required_unit(value_expr)
                    } else {
                        self.required(value_expr)
                    };
                    self.expected_nullable = saved_expected;
                    let Some(slot) = evaluated? else {
                        for skipped in arg_iter {
                            if let Some(skipped_arg) = arguments.get(skipped.argument_index()) {
                                self.unreachable_drop_scopes
                                    .push(self.span(skipped_arg.value));
                            }
                        }
                        return Ok(None);
                    };
                    let mut value = self.adapt(slot, value_expr, param_ty)?;
                    value = self.snapshot_binding_if_name(value_expr, value)?;
                    self.repoint_temporary(value_expr, value);
                    delivered.push(value_expr);
                    lowered_slots[arg.parameter_index()] = Some(value);
                }
                ParameterMode::Borrow => {
                    if let Some(loan) = self.borrowed_move_only_loan(value_expr, param_ty)? {
                        view_reads.push(value_expr);
                        lowered_slots[arg.parameter_index()] = Some(loan);
                    } else if let Some(view) = self.narrowed_view(value_expr)? {
                        view_reads.push(value_expr);
                        lowered_slots[arg.parameter_index()] = Some(view);
                    } else {
                        let Some(slot) =
                            self.with_expected_nullable(param_ty, call_arg_span, |this| {
                                this.required(value_expr)
                            })?
                        else {
                            for skipped in arg_iter {
                                if let Some(skipped_arg) = arguments.get(skipped.argument_index()) {
                                    self.unreachable_drop_scopes
                                        .push(self.span(skipped_arg.value));
                                }
                            }
                            return Ok(None);
                        };
                        let loan = self.named_argument_loan(
                            call,
                            value_expr,
                            slot,
                            arg.parameter_type(),
                            call_arg_span,
                            span,
                        )?;
                        arg_loans.push(loan);
                        self.pending_call_loans.push(loan);
                        lowered_slots[arg.parameter_index()] = Some(loan);
                    }
                }
                ParameterMode::Inout => {
                    return Err(error(LoweringErrorKind::UnsupportedNode, call_arg_span));
                }
            }
        }
        let lowered_args: Vec<Slot> = lowered_slots
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        for expr in delivered {
            self.deliver(expr);
        }
        let (call_receiver, call_arguments) = if is_extension {
            let mut ext_args = Vec::with_capacity(lowered_args.len() + 1);
            ext_args.push(receiver_loan);
            ext_args.extend(lowered_args);
            (None, ext_args)
        } else {
            (Some(receiver_loan), lowered_args)
        };
        let op = ROp::DirectCall {
            callee,
            receiver: call_receiver,
            arguments: call_arguments,
        };
        let wrapped = if self.is_nothing(return_ty) {
            self.push(op, Vec::new(), span)?;
            self.terminate(RTerm::Unreachable, span)?;
            return Ok(None);
        } else if self.is_unit(return_ty) {
            self.owner_unit_call(call, op, span)?;
            let unit_ssa = self.ssa_type(return_ty, span)?;
            let unit_slot = self.value(
                ROp::Constant(ScalarConstant::Unit),
                EntityType::Value(unit_ssa),
                span,
            )?;
            self.wrap_safe_result(unit_slot, unit_ssa, result_ssa, span)?
        } else {
            let return_ssa = self.ssa_type(return_ty, span)?;
            let raw = self.value(op, EntityType::Value(return_ssa), span)?;
            self.wrap_safe_result(raw, return_ssa, result_ssa, span)?
        };
        for loan in arg_loans.into_iter().rev() {
            self.end_short_call_loan(loan, span)?;
            self.pending_call_loans.retain(|&active| active != loan);
        }
        Ok(Some((wrapped, view_reads)))
    }

    fn safe_builtin_display_call(
        &mut self,
        call: UnitExpressionId,
        receiver: ExpressionId,
        receiver_desc_ty: UnitTypeId,
        builtin: lang_frontend::type_checking::BuiltinType,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        use lang_frontend::type_checking::BuiltinType;

        let receiver_ty = self.expression_type(receiver)?;
        let inner_ty = self.c(receiver_desc_ty);
        let non_null = receiver_ty == inner_ty;
        let inner_ssa = self.ssa_type(inner_ty, span)?;
        let return_ty = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::String)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let return_ssa = self.ssa_type(return_ty, span)?;
        let result_ssa = self.ssa_type(self.expression_type(expression)?, span)?;

        if non_null {
            let raw = if builtin == BuiltinType::String {
                let (source, created_loans, view_reads) =
                    if let Some((loan, created)) = self.shared_borrowed_string_loan(receiver)? {
                        (loan, created.into_iter().collect(), vec![receiver])
                    } else if let Some(view) = self.narrowed_view(receiver)? {
                        (view, Vec::new(), vec![receiver])
                    } else {
                        let Some(owner) = self.required(receiver)? else {
                            return Ok(Lowered::Diverged);
                        };
                        let receiver_span = self.span(receiver);
                        let place = self.value(
                            ROp::RootPlace { owner },
                            EntityType::Place(return_ssa),
                            receiver_span,
                        )?;
                        let loan = self.value(
                            ROp::BorrowBegin {
                                place,
                                kind: LoanKind::Shared,
                            },
                            EntityType::Loan {
                                kind: LoanKind::Shared,
                                target: return_ssa,
                            },
                            receiver_span,
                        )?;
                        (loan, vec![loan], Vec::new())
                    };
                let raw = self.value(
                    ROp::StringClone { source },
                    EntityType::Value(return_ssa),
                    span,
                )?;
                for loan in created_loans.into_iter().rev() {
                    self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
                }
                self.drops(UnitDropPoint::CallReturn(call))?;
                for read in view_reads {
                    self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
                }
                raw
            } else {
                let Some(value) = self.required(receiver)? else {
                    return Ok(Lowered::Diverged);
                };
                let raw = self.value(
                    ROp::StringFromScalar { scalar: value },
                    EntityType::Value(return_ssa),
                    span,
                )?;
                self.drops(UnitDropPoint::CallReturn(call))?;
                raw
            };
            let wrapped = self.wrap_safe_result(raw, return_ssa, result_ssa, span)?;
            return Ok(Lowered::Value(wrapped));
        }

        let root = self.ungrouped_expr(receiver)?;
        let mut receiver_field_loans = Vec::new();
        let mut receiver_field_reads = Vec::new();
        let borrowed_loan = if self.move_only(receiver_ty)
            && let Some((rc_root, _)) = self.inputs.rc_value_access(root)
        {
            let (loan, created, reads) = self.rc_payload_loan(rc_root, span)?;
            self.pending_call_loans.extend(&created);
            receiver_field_loans = created;
            receiver_field_reads = reads;
            Some(loan)
        } else if self.move_only(receiver_ty)
            && self
                .inputs
                .typed
                .aggregate_projection(self.unit(root))
                .is_some_and(|projection| {
                    projection.kind()
                        == lang_frontend::type_checking::UnitAggregateProjectionKind::Field
                })
        {
            let (loan, created, reads) = self.field_projection_loan(root, span)?;
            self.pending_call_loans.extend(&created);
            receiver_field_loans = created;
            receiver_field_reads = reads;
            Some(loan)
        } else {
            match self.node(root)? {
                (Expression::Name, name_span) if self.move_only(receiver_ty) => {
                    let symbol = self.reference(name_span)?;
                    self.borrowed.get(&symbol).copied()
                }
                _ => None,
            }
        };
        let owner = if let Some(loan) = borrowed_loan {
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

        let outer_pending_loans = self.pending_call_loans.clone();
        let outer_views = self.active_views.clone();
        self.enter(present);
        self.pending_call_loans.push(view);
        let raw = if builtin == BuiltinType::String {
            let raw = self.value(
                ROp::StringClone { source: view },
                EntityType::Value(return_ssa),
                span,
            )?;
            self.push(ROp::BorrowEnd { loan: view }, Vec::new(), span)?;
            raw
        } else {
            let scalar = self.value(
                ROp::ReadLoan { loan: view },
                EntityType::Value(inner_ssa),
                span,
            )?;
            self.push(ROp::BorrowEnd { loan: view }, Vec::new(), span)?;
            self.value(
                ROp::StringFromScalar { scalar },
                EntityType::Value(return_ssa),
                span,
            )?
        };
        let wrapped = self.wrap_safe_result(raw, return_ssa, result_ssa, span)?;
        self.push(ROp::Alias { source: wrapped }, vec![result], span)?;
        self.goto(join, span)?;
        self.pending_call_loans = outer_pending_loans;
        self.active_views = outer_views;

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
        for loan in receiver_field_loans.into_iter().rev() {
            self.end_short_call_loan(loan, span)?;
            self.pending_call_loans.retain(|&active| active != loan);
        }
        self.drops(UnitDropPoint::CallReturn(call))?;
        self.safe_receiver_drops(receiver)?;
        for read in receiver_field_reads {
            self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
        }
        Ok(Lowered::Value(result))
    }

    fn safe_receiver_drops(&mut self, mut operand: ExpressionId) -> Result<(), LoweringError> {
        loop {
            self.drops(UnitDropPoint::AfterExpression(self.unit(operand)))?;
            match self.node(operand)? {
                (Expression::Group { expression: inner }, _) => operand = inner,
                _ => return Ok(()),
            }
        }
    }
}
