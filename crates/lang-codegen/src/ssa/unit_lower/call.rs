//! compilation-unit source call 的 Value delivery 与同步 shared-Borrow lowering。

use super::{
    LoweredValue, UnitExpressionLowerer, builtin_type, lowering_error, require_value,
    resolve_concrete_type, span_contains, span_key, strictly_contains,
};
use crate::ssa::{
    LoweringError, LoweringErrorKind,
    model::{EntityId, EntityType, LoanId, Operation, Origin, PlaceAccess, TerminatorKind},
};
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{
        UnitDropPoint, UnitLoanTarget, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
        UnitValueDeliveryKind,
    },
    parser::{Expression, Statement},
    source::Span,
    type_checking::{
        BuiltinType, Copyability, ExpressionCategory, ParameterMode, UnitCallDescriptor,
        UnitCallReceiverOrigin, UnitCallTarget, UnitExpressionId, UnitTypeId,
    },
};

pub(super) struct LoweredCallArguments {
    pub(super) arguments: Vec<EntityId>,
    pub(super) created_loans: Vec<(LoanId, Span)>,
}

impl UnitExpressionLowerer<'_> {
    pub(super) fn lower_name(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<LoweredValue, LoweringError> {
        let symbol = self
            .references
            .get(&span_key(span))
            .copied()
            .ok_or_else(|| lowering_error(LoweringErrorKind::UnsupportedNode, span))?;
        if let Some(value) = self.bindings.get(&symbol).copied() {
            return self.lower_narrowed_char_name(expression, symbol, value, span);
        }
        let loan = self
            .borrow_bindings
            .get(&symbol)
            .copied()
            .ok_or_else(|| lowering_error(LoweringErrorKind::UnsupportedNode, span))?;
        let id = UnitExpressionId::new(self.source_unit, expression);
        let ty = self
            .typed
            .expression_type(id)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        if self.typed.copyability(ty) != Copyability::Copyable {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        let ty = self.expression_ssa_type(expression, span)?;
        let (_, results) = self
            .function
            .append_instruction(
                self.block,
                Operation::Read {
                    source: PlaceAccess::Loan(loan),
                },
                vec![EntityType::Value(ty)],
                Origin::Source(span),
            )
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
        Ok(LoweredValue::Value(require_value(results[0], span)?))
    }

    pub(super) fn lower_call(
        &mut self,
        expression: ExpressionId,
        _callee_expression: ExpressionId,
        arguments: &[lang_frontend::parser::CallArgument],
        span: Span,
    ) -> Result<LoweredValue, LoweringError> {
        let call = UnitExpressionId::new(self.source_unit, expression);
        let descriptor = self
            .typed
            .call(call)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        // SPEC-0918：线程调用只在 refine 路径降级，兼容路径报结构化不支持。
        if self.typed.ownership_primitive(call).is_some()
            || crate::ssa::thread_spawn::thread_spawn_argument(descriptor).is_some()
            || self.typed.thread_join_receiver(call).is_some()
        {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        if let Some(receiver) =
            crate::ssa::lowering_support::non_completing_call_receiver(self.typed, call)
        {
            if receiver.source_unit() != self.source_unit {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            }
            return match self.lower(receiver.expression())? {
                LoweredValue::Diverged => Ok(LoweredValue::Diverged),
                _ => Err(lowering_error(LoweringErrorKind::InvalidModel, span)),
            };
        }
        let function_value = descriptor.target() == UnitCallTarget::FunctionValue;
        if !self.supports_control_prefix(span)
            && !self.supports_direct_control_prefix(call, arguments, descriptor, span)?
            && arguments.iter().any(|argument| {
                self.argument_contains_control_transfer(argument.value, function_value)
            })
        {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        if descriptor.text_primitive().is_some() {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        if descriptor.aborts() {
            let Some(lowered) = self.lower_call_arguments(call, arguments, descriptor, span)?
            else {
                return Ok(LoweredValue::Diverged);
            };
            let [EntityId::Loan(message)] = lowered.arguments.as_slice() else {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            };
            self.function
                .set_abort_terminator(
                    self.block,
                    crate::ssa::model::AbortReason::Error { message: *message },
                    Origin::Source(span),
                )
                .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
            return Ok(LoweredValue::Diverged);
        }
        if descriptor.prints_line() {
            let Some(LoweredCallArguments {
                arguments: lowered,
                created_loans,
            }) = self.lower_call_arguments(call, arguments, descriptor, span)?
            else {
                return Ok(LoweredValue::Diverged);
            };
            let [EntityId::Loan(loan)] = lowered.as_slice() else {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            };
            self.function
                .append_instruction(
                    self.block,
                    Operation::PrintString { value: *loan },
                    Vec::new(),
                    Origin::Source(span),
                )
                .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
            for (loan, end_span) in created_loans.into_iter().rev() {
                self.function
                    .append_instruction(
                        self.block,
                        Operation::BorrowEnd { loan },
                        Vec::new(),
                        Origin::Source(end_span),
                    )
                    .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, end_span))?;
            }
            self.emit_borrow_argument_expression_drops(call)?;
            self.emit_drops(UnitDropPoint::CallReturn(call))?;
            return Ok(LoweredValue::Unit);
        }
        match descriptor.target() {
            UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_) => {}
            UnitCallTarget::External(_) | UnitCallTarget::FunctionValue => {
                return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
            }
        }
        if arguments.len() != descriptor.arguments().len()
            || descriptor
                .arguments()
                .iter()
                .any(|argument| argument.mode() == ParameterMode::Inout)
        {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        let receiver = descriptor
            .receiver()
            .map(|receiver| {
                resolve_concrete_type(
                    self.typed,
                    receiver.ty(),
                    self.substitutions,
                    self.static_self,
                    span,
                )
            })
            .transpose()?;
        if let Some((operand, builtin)) =
            crate::ssa::lowering_support::builtin_display_call(self.typed, descriptor, receiver)
        {
            if operand.source_unit() != self.source_unit {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            }
            return self.lower_builtin_display(expression, descriptor, operand, builtin, span);
        }
        // The planner already resolved receiver/recipe routing and every callback slot.
        let resolved = self
            .source_plan
            .call_site(self.source_token, call)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let pending_this = self.supports_control_prefix(span)
            && receiver.is_some_and(|ty| self.typed.copyability(ty) == Copyability::MoveOnly)
            && descriptor.receiver().is_some_and(|receiver| {
                receiver.mode() == ParameterMode::Value
                    && (matches!(receiver.origin(), UnitCallReceiverOrigin::ImplicitThis(_))
                        || self.owned.conditional_receiver_delivery(call).is_some())
            });
        let pending_receiver = descriptor.receiver().and_then(|descriptor| {
            if self.supports_control_prefix(span)
                && descriptor.mode() == ParameterMode::Value
                && self.owned.conditional_receiver_delivery(call).is_none()
                && receiver.is_some_and(|ty| self.typed.copyability(ty) == Copyability::MoveOnly)
                && let UnitCallReceiverOrigin::Expression(origin) = descriptor.origin()
            {
                Some(origin)
            } else {
                None
            }
        });
        let receiver = self.lower_call_receiver(call, descriptor, span)?;
        if receiver.is_none() && descriptor.receiver().is_some() {
            return Ok(LoweredValue::Diverged);
        }
        if !resolved.delegation().is_empty() {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        let mut receiver = receiver;
        if let (Some(origin), Some(receiver)) = (pending_receiver, &receiver) {
            // Value receiver 在实参全部完成前仍由当前调用方持有。
            self.temporaries
                .insert(origin, require_value(receiver.entity, span)?);
        }
        let receiver_start = self.pending_operands.len();
        if let Some(receiver) = &receiver {
            self.pending_operands.push(receiver.entity);
            self.pending_operands.extend(
                receiver
                    .created_loans
                    .iter()
                    .map(|(loan, _)| EntityId::Loan(*loan)),
            );
            if let Some(writeback) = &receiver.writeback {
                self.pending_operands
                    .push(EntityId::Value(writeback.original));
                self.pending_operands.push(EntityId::Place(writeback.place));
            }
        }
        // Receiver 帧先于实参帧；reservation 尚无 loan，提前退出只结束实际建立的 loan。
        if let Some(receiver) = &receiver {
            self.pending_call_frames
                .push(super::call_lifetimes::PendingCallFrame {
                    call,
                    receiver: true,
                    loan_arguments: Vec::new(),
                    loop_depth: self.loops.len(),
                    pending_start: receiver_start,
                    control_prefix_temporaries: Vec::new(),
                    created_loans: (receiver_start + 1
                        ..receiver_start + 1 + receiver.created_loans.len())
                        .collect(),
                });
        }
        #[cfg(feature = "d10-catalog-experiment")]
        let audit = self.compatibility_call_audit(call);
        let lowered_arguments = self.lower_call_arguments(call, arguments, descriptor, span);
        if receiver.is_some() {
            self.pending_call_frames.pop();
        }
        let Some(LoweredCallArguments {
            arguments,
            created_loans,
        }) = lowered_arguments?
        else {
            self.pending_operands.truncate(receiver_start);
            return Ok(LoweredValue::Diverged);
        };
        let key = resolved
            .dispatch_key()
            .ok_or_else(|| lowering_error(LoweringErrorKind::InvalidModel, span))?;
        let callee = self
            .function_ids
            .get(key)
            .copied()
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        if let Some(receiver) = &mut receiver {
            let mut rebound = self.pending_operands[receiver_start..].iter().copied();
            receiver.entity = rebound
                .next()
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
            for (loan, _) in &mut receiver.created_loans {
                let Some(EntityId::Loan(replacement)) = rebound.next() else {
                    return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
                };
                *loan = replacement;
            }
            if let Some(writeback) = &mut receiver.writeback {
                writeback.original = require_value(
                    rebound
                        .next()
                        .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?,
                    span,
                )?;
                let Some(EntityId::Place(place)) = rebound.next() else {
                    return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
                };
                // RootPlaceTake 尚只验证直接 owner/place；跨块关系留待独立扩展。
                if place != writeback.place
                    && matches!(
                        writeback.kind,
                        super::receiver::ReceiverWritebackKind::MoveOnly
                    )
                {
                    return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
                }
                writeback.place = place;
            }
        }
        self.pending_operands.truncate(receiver_start);
        if let Some(receiver) = &mut receiver {
            // Borrow 实参仍存活；只有完整实参求值成功后才激活 receiver。
            self.activate_call_receiver(call, receiver, span)?;
        }
        if let (Some(origin), Some(receiver)) = (pending_receiver, &receiver) {
            self.take_owned_temporary_origin(origin, require_value(receiver.entity, span)?, span)?;
        }
        if pending_this {
            let receiver = receiver
                .as_ref()
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
            self.take_owned_receiver(require_value(receiver.entity, span)?, span)?;
        }
        let return_type = resolve_concrete_type(
            self.typed,
            descriptor.return_type(),
            self.substitutions,
            self.static_self,
            span,
        )?;
        let result_builtin = builtin_type(self.typed, return_type);
        let result_types = if matches!(
            result_builtin,
            Some(BuiltinType::Unit | BuiltinType::Nothing)
        ) {
            Vec::new()
        } else if matches!(
            self.typed.types().get(return_type),
            Some(lang_frontend::type_checking::UnitTypeKind::Function { .. })
        ) {
            vec![EntityType::Value(self.callable_abi.return_type(
                self.source_plan,
                self.callable_abi.source_token(resolved.key(), span)?,
                span,
            )?)]
        } else {
            vec![EntityType::Value(
                *self
                    .type_ids
                    .get(&return_type)
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?,
            )]
        };
        // Trusted text extensions have no nominal owner. Their shared receiver is
        // the first static ABI argument, while its existing cleanup frame stays intact.
        let text_extension = match descriptor.target() {
            UnitCallTarget::Declaration(id) => self
                .typed
                .signatures()
                .declaration(id)
                .and_then(|signature| signature.callable())
                .is_some_and(|signature| signature.text_extension().is_some()),
            _ => false,
        };
        let mut arguments = arguments;
        let call_receiver = receiver.as_ref().map(|receiver| receiver.entity);
        let call_receiver = if text_extension {
            arguments.insert(
                0,
                call_receiver
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?,
            );
            None
        } else {
            call_receiver
        };
        let (_, results) = self
            .function
            .append_instruction(
                self.block,
                Operation::DirectCall {
                    callee,
                    receiver: call_receiver,
                    arguments,
                },
                result_types,
                Origin::Source(span),
            )
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
        if result_builtin == Some(BuiltinType::Nothing) {
            self.function
                .set_terminator(
                    self.block,
                    TerminatorKind::Unreachable,
                    Origin::Source(span),
                )
                .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
            return Ok(LoweredValue::Diverged);
        }
        self.validate_nullable_proofs(&self.bindings, &self.nullable_proofs, span)?;
        for (loan, end_span) in created_loans.into_iter().rev() {
            self.function
                .append_instruction(
                    self.block,
                    Operation::BorrowEnd { loan },
                    Vec::new(),
                    Origin::Source(end_span),
                )
                .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, end_span))?;
        }
        if let Some(receiver) = receiver {
            for (loan, end_span) in receiver.created_loans.into_iter().rev() {
                self.function
                    .append_instruction(
                        self.block,
                        Operation::BorrowEnd { loan },
                        Vec::new(),
                        Origin::Source(end_span),
                    )
                    .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, end_span))?;
            }
            if let Some(writeback) = receiver.writeback {
                if self.bindings.get(&writeback.symbol).copied()
                    != Some(LoweredValue::Value(writeback.original))
                {
                    return Err(lowering_error(
                        LoweringErrorKind::MissingFact,
                        writeback.span,
                    ));
                }
                let operation = match writeback.kind {
                    super::receiver::ReceiverWritebackKind::Copyable => Operation::Read {
                        source: PlaceAccess::Place(writeback.place),
                    },
                    super::receiver::ReceiverWritebackKind::MoveOnly => Operation::RootPlaceTake {
                        owner: writeback.original,
                        place: writeback.place,
                    },
                };
                let (_, values) = self
                    .function
                    .append_instruction(
                        self.block,
                        operation,
                        vec![EntityType::Value(writeback.target)],
                        Origin::Source(writeback.span),
                    )
                    .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, writeback.span))?;
                let value = require_value(values[0], writeback.span)?;
                self.bindings
                    .insert(writeback.symbol, LoweredValue::Value(value));
            }
        }
        self.emit_borrow_argument_expression_drops(call)?;
        self.emit_drops(UnitDropPoint::CallReturn(call))?;
        #[cfg(feature = "d10-catalog-experiment")]
        if let Some(audit) = audit {
            crate::ssa::d10_project_audit::compatibility::finish_call(audit, self.function);
        }
        match results.as_slice() {
            [] => Ok(LoweredValue::Unit),
            [result] => Ok(LoweredValue::Value(require_value(*result, span)?)),
            _ => Err(lowering_error(LoweringErrorKind::InvalidModel, span)),
        }
    }

    fn lower_builtin_display(
        &mut self,
        expression: ExpressionId,
        descriptor: &UnitCallDescriptor,
        operand: UnitExpressionId,
        builtin: BuiltinType,
        span: Span,
    ) -> Result<LoweredValue, LoweringError> {
        let ty = self.expression_ssa_type(expression, span)?;
        if builtin != BuiltinType::String {
            let scalar = match self.lower(operand.expression())? {
                LoweredValue::Value(value) => value,
                LoweredValue::Diverged => return Ok(LoweredValue::Diverged),
                LoweredValue::Unit => {
                    return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
                }
            };
            let result = self.append_scalar(Operation::StringFromScalar { scalar }, ty, span)?;
            self.emit_drops(UnitDropPoint::CallReturn(descriptor.expression()))?;
            return Ok(result);
        }
        let call = descriptor.expression();
        let root = self.ungroup_nullable_text_operand(operand.expression(), span)?;
        let (source, loans) = if self
            .typed
            .aggregate_projection(UnitExpressionId::new(self.source_unit, root))
            .is_some()
        {
            let fact = self
                .owned
                .receiver_fact(call)
                .filter(|fact| {
                    fact.kind() == UnitReceiverOwnershipKind::SharedLoan
                        && fact.source() == UnitCallReceiverOrigin::Expression(operand)
                        && descriptor
                            .receiver()
                            .is_some_and(|receiver| receiver.ty() == fact.receiver_type())
                })
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
            let target = match fact.target() {
                UnitReceiverOwnershipTarget::Place(place) => UnitLoanTarget::Place(place.clone()),
                UnitReceiverOwnershipTarget::Temporary(owner) => UnitLoanTarget::Temporary(*owner),
                UnitReceiverOwnershipTarget::This(_) => {
                    return Err(lowering_error(LoweringErrorKind::MissingFact, span));
                }
            };
            let Some(loans) = self.lower_shared_heap_field_chain(root, &target, span)? else {
                return Ok(LoweredValue::Diverged);
            };
            let source = *loans
                .last()
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
            (source, loans.into_iter().map(|loan| (loan, span)).collect())
        } else {
            let Some(receiver) = self.lower_call_receiver(call, descriptor, span)? else {
                return Ok(LoweredValue::Diverged);
            };
            let EntityId::Loan(source) = receiver.entity else {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            };
            (source, receiver.created_loans)
        };
        let result = self.append_scalar(Operation::StringClone { source }, ty, span)?;
        for (loan, end_span) in loans.into_iter().rev() {
            self.function
                .append_instruction(
                    self.block,
                    Operation::BorrowEnd { loan },
                    Vec::new(),
                    Origin::Source(end_span),
                )
                .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, end_span))?;
        }
        self.emit_drops(UnitDropPoint::CallReturn(call))?;
        Ok(result)
    }

    pub(super) fn emit_borrow_argument_expression_drops(
        &mut self,
        call: UnitExpressionId,
    ) -> Result<(), LoweringError> {
        let arguments = self
            .owned
            .loans()
            .iter()
            .filter(|loan| loan.call() == call)
            .map(|loan| loan.argument())
            .collect::<Vec<_>>();
        for argument in arguments {
            if self.emit_nullable_when_borrow_drops(call, argument)? {
                continue;
            }
            self.emit_drops(UnitDropPoint::AfterExpression(argument))?;
        }
        Ok(())
    }

    pub(super) fn lower_call_arguments(
        &mut self,
        call: UnitExpressionId,
        arguments: &[lang_frontend::parser::CallArgument],
        descriptor: &UnitCallDescriptor,
        span: Span,
    ) -> Result<Option<LoweredCallArguments>, LoweringError> {
        self.pending_call_frames
            .push(super::call_lifetimes::PendingCallFrame {
                call,
                receiver: false,
                loan_arguments: Vec::new(),
                loop_depth: self.loops.len(),
                pending_start: self.pending_operands.len(),
                created_loans: Vec::new(),
                control_prefix_temporaries: Vec::new(),
            });
        let result = self.lower_call_arguments_in_frame(call, arguments, descriptor, span);
        self.pending_call_frames.pop();
        result
    }

    fn lower_call_arguments_in_frame(
        &mut self,
        call: UnitExpressionId,
        arguments: &[lang_frontend::parser::CallArgument],
        descriptor: &UnitCallDescriptor,
        span: Span,
    ) -> Result<Option<LoweredCallArguments>, LoweringError> {
        if arguments.len() != descriptor.arguments().len() {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        let pending_start = self.pending_operands.len();
        let general_prefix = self.supports_control_prefix(span);
        let direct_prefix = !general_prefix
            && self.supports_direct_control_prefix(call, arguments, descriptor, span)?;
        let control_prefix = general_prefix || direct_prefix;
        let prefix_only = self
            .source_plan
            .call_site(self.source_token, call)
            .is_some_and(|site| site.dispatch_key().is_none());
        let mut ordered = vec![None; descriptor.arguments().len()];
        let mut created_loans = Vec::new();
        for (argument_index, argument) in arguments.iter().enumerate() {
            let mapping = descriptor
                .arguments()
                .iter()
                .find(|mapping| mapping.argument_index() == argument_index)
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, argument.span))?;
            let entity = match mapping.mode() {
                ParameterMode::Value => {
                    if prefix_only
                        && self.is_unit_value_call_prefix(
                            descriptor,
                            mapping.parameter_type(),
                            argument,
                        )
                    {
                        match self.lower(argument.value)? {
                            LoweredValue::Unit => continue,
                            LoweredValue::Diverged => {
                                self.pending_operands.truncate(pending_start);
                                return Ok(None);
                            }
                            LoweredValue::Value(value)
                                if self
                                    .function
                                    .entity(EntityId::Value(value))
                                    .map(|entity| entity.ty)
                                    == Some(EntityType::Value(
                                        self.expression_ssa_type(argument.value, argument.span)?,
                                    )) =>
                            {
                                continue;
                            }
                            LoweredValue::Value(_) => {
                                return Err(lowering_error(
                                    LoweringErrorKind::InvalidModel,
                                    argument.span,
                                ));
                            }
                        }
                    }
                    match self.lower_value_argument(
                        call,
                        argument.value,
                        mapping.parameter_type(),
                        argument.span,
                    )? {
                        LoweredValue::Value(value) => {
                            let argument_id =
                                UnitExpressionId::new(self.source_unit, argument.value);
                            if control_prefix
                                && self.typed.expression_type(argument_id).is_some_and(|ty| {
                                    self.typed.copyability(ty) == Copyability::MoveOnly
                                })
                            {
                                let origin = self
                                    .constant_materialization_origin(argument_id, argument.span)?
                                    .unwrap_or(argument_id);
                                self.temporaries.insert(origin, value);
                            }
                            EntityId::Value(value)
                        }
                        LoweredValue::Diverged => {
                            self.pending_operands.truncate(pending_start);
                            return Ok(None);
                        }
                        LoweredValue::Unit => {
                            return Err(lowering_error(
                                LoweringErrorKind::InvalidModel,
                                argument.span,
                            ));
                        }
                    }
                }
                ParameterMode::Borrow => {
                    let argument_id = UnitExpressionId::new(self.source_unit, argument.value);
                    let argument_type =
                        self.typed.expression_type(argument_id).ok_or_else(|| {
                            lowering_error(LoweringErrorKind::MissingFact, argument.span)
                        })?;
                    let argument_type = resolve_concrete_type(
                        self.typed,
                        argument_type,
                        self.substitutions,
                        self.static_self,
                        argument.span,
                    )?;
                    if builtin_type(self.typed, argument_type) == Some(BuiltinType::Nothing) {
                        return match self.lower(argument.value)? {
                            LoweredValue::Diverged => {
                                self.pending_operands.truncate(pending_start);
                                Ok(None)
                            }
                            LoweredValue::Value(_) | LoweredValue::Unit => Err(lowering_error(
                                LoweringErrorKind::InvalidModel,
                                argument.span,
                            )),
                        };
                    }
                    let parameter_type = resolve_concrete_type(
                        self.typed,
                        mapping.parameter_type(),
                        self.substitutions,
                        self.static_self,
                        argument.span,
                    )?;
                    let function_parameter = matches!(
                        self.typed.types().get(parameter_type),
                        Some(lang_frontend::type_checking::UnitTypeKind::Function { .. })
                    );
                    if function_parameter {
                        return Err(lowering_error(
                            LoweringErrorKind::UnsupportedNode,
                            argument.span,
                        ));
                    }
                    let target = self.type_ids.get(&parameter_type).copied().ok_or_else(|| {
                        lowering_error(LoweringErrorKind::MissingFact, argument.span)
                    })?;
                    let (loan, created, end_span) = self.lower_borrow_argument(
                        call,
                        argument.value,
                        target,
                        argument.span,
                        span,
                    )?;
                    let mut argument_slots = Vec::new();
                    for created in created {
                        let pending_index = self.pending_operands.len();
                        // The final loan uses the argument slot appended below; only
                        // its derived parents need extra pending slots.
                        if created != loan {
                            self.pending_operands.push(EntityId::Loan(created));
                        }
                        argument_slots.push(pending_index);
                        created_loans.push((pending_index, end_span));
                        self.pending_call_frames
                            .last_mut()
                            .expect("call frame is active")
                            .created_loans
                            .push(pending_index);
                    }
                    self.pending_call_frames
                        .last_mut()
                        .expect("call frame is active")
                        .loan_arguments
                        .push((
                            UnitExpressionId::new(self.source_unit, argument.value),
                            argument_slots,
                        ));
                    EntityId::Loan(loan)
                }
                ParameterMode::Inout => {
                    return Err(lowering_error(
                        LoweringErrorKind::UnsupportedNode,
                        argument.span,
                    ));
                }
            };
            let argument_id = UnitExpressionId::new(self.source_unit, argument.value);
            if direct_prefix && self.temporaries.contains_key(&argument_id) {
                self.pending_call_frames
                    .last_mut()
                    .expect("call frame is active")
                    .control_prefix_temporaries
                    .push(argument_id);
            }
            let pending_index = self.pending_operands.len();
            self.pending_operands.push(entity);
            let slot = ordered
                .get_mut(mapping.parameter_index())
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, argument.span))?;
            if slot.replace(pending_index).is_some() {
                return Err(lowering_error(
                    LoweringErrorKind::MissingFact,
                    argument.span,
                ));
            }
        }
        let arguments = ordered
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let arguments = arguments
            .into_iter()
            .map(|index| self.pending_operands[index])
            .collect::<Vec<_>>();
        if control_prefix {
            // 正常提交的 Value 实参由 callee 接管；Borrow owner 留到 CallReturn 清理。
            self.temporaries
                .retain(|_, value| !arguments.contains(&EntityId::Value(*value)));
        }
        let created_loans = created_loans
            .into_iter()
            .map(|(index, end_span)| {
                let EntityId::Loan(loan) = self.pending_operands[index] else {
                    return Err(lowering_error(LoweringErrorKind::InvalidModel, end_span));
                };
                Ok((loan, end_span))
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.validate_nullable_proofs(&self.bindings, &self.nullable_proofs, span)?;
        self.pending_operands.truncate(pending_start);
        Ok(Some(LoweredCallArguments {
            arguments,
            created_loans,
        }))
    }

    fn is_unit_value_call_prefix(
        &self,
        descriptor: &UnitCallDescriptor,
        parameter_type: UnitTypeId,
        argument: &lang_frontend::parser::CallArgument,
    ) -> bool {
        let concrete = |ty| {
            resolve_concrete_type(
                self.typed,
                ty,
                self.substitutions,
                self.static_self,
                argument.span,
            )
            .ok()
        };
        let value = self
            .typed
            .expression_type(UnitExpressionId::new(self.source_unit, argument.value))
            .and_then(concrete);
        if value.and_then(|ty| builtin_type(self.typed, ty)) != Some(BuiltinType::Unit) {
            return false;
        }
        concrete(parameter_type).is_some_and(|parameter| {
            crate::ssa::lowering_support::unit_argument_in_nondispatching_call(
                self.typed,
                self.owned,
                descriptor,
                ParameterMode::Value,
                parameter,
                value,
            )
        })
    }

    pub(super) fn lower_value_argument(
        &mut self,
        call: UnitExpressionId,
        argument: ExpressionId,
        parameter_type: lang_frontend::type_checking::UnitTypeId,
        span: Span,
    ) -> Result<LoweredValue, LoweringError> {
        if let Some(value) = self.lower_nullable_when_value(call, argument, parameter_type, span)? {
            return Ok(value);
        }
        let value = match self.lower(argument)? {
            LoweredValue::Value(value) => value,
            LoweredValue::Unit => self.materialize_unit_value(argument, span)?,
            LoweredValue::Diverged => return Ok(LoweredValue::Diverged),
        };
        let argument = UnitExpressionId::new(self.source_unit, argument);
        let mut deliveries = self
            .owned
            .value_deliveries()
            .iter()
            .filter(|delivery| delivery.call() == call && delivery.argument() == argument);
        let delivery = deliveries
            .next()
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let ty = self
            .typed
            .expression_type(argument)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let expected = match (
            self.typed.expression_category(argument),
            self.typed.copyability(ty),
        ) {
            (Some(ExpressionCategory::Temporary), _) => UnitValueDeliveryKind::Temporary,
            (Some(ExpressionCategory::Place), Copyability::Copyable) => UnitValueDeliveryKind::Copy,
            (Some(ExpressionCategory::Place), Copyability::MoveOnly) => UnitValueDeliveryKind::Move,
            _ => return Err(lowering_error(LoweringErrorKind::MissingFact, span)),
        };
        if deliveries.next().is_some() || delivery.kind() != expected {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        match expected {
            UnitValueDeliveryKind::Copy => {}
            UnitValueDeliveryKind::Move => {
                let place = delivery
                    .place()
                    .filter(|place| place.is_root())
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
                let actual = self.direct_place_symbol(argument.expression(), span)?;
                if actual != place.root()
                    || self.bindings.get(&actual).copied() != Some(LoweredValue::Value(value))
                {
                    return Err(lowering_error(LoweringErrorKind::MissingFact, span));
                }
            }
            UnitValueDeliveryKind::Temporary => {
                self.validate_temporary_delivery_origin(argument, delivery.source(), span)?;
            }
        }
        let (value, transferred) =
            self.adapt_owned_value_to_expected(argument.expression(), value, parameter_type, span)?;
        match expected {
            UnitValueDeliveryKind::Copy if !transferred => {}
            UnitValueDeliveryKind::Move => {
                let place = delivery
                    .place()
                    .filter(|place| place.is_root())
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
                if !transferred {
                    self.take_owned_binding(place.root(), value, span)?;
                }
            }
            UnitValueDeliveryKind::Temporary => {
                if !transferred && self.typed.copyability(ty) == Copyability::MoveOnly {
                    self.take_owned_temporary(value, span)?;
                }
            }
            UnitValueDeliveryKind::Copy => {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            }
        }
        Ok(LoweredValue::Value(value))
    }

    fn argument_contains_control_transfer(
        &self,
        argument: ExpressionId,
        function_value: bool,
    ) -> bool {
        let Ok(argument) = self.parsed.ast().expressions().get(argument) else {
            return true;
        };
        self.parsed
            .ast()
            .expressions()
            .iter()
            .filter(|(_, candidate)| {
                span_contains(argument.span(), candidate.span())
                    && matches!(
                        candidate.payload(),
                        Expression::Return { .. }
                            | Expression::Break { .. }
                            | Expression::Continue { .. }
                    )
            })
            .any(|(_, candidate)| {
                let nested_lambda = self.parsed.ast().expressions().iter().any(|(_, boundary)| {
                    matches!(boundary.payload(), Expression::Lambda { .. })
                        && span_contains(argument.span(), boundary.span())
                        && strictly_contains(boundary.span(), candidate.span())
                });
                if nested_lambda {
                    return false;
                }
                match candidate.payload() {
                    Expression::Return { .. } => true,
                    Expression::Break { .. } | Expression::Continue { .. } => {
                        function_value
                            || !self.parsed.ast().statements().iter().any(|(_, boundary)| {
                                let body = match boundary.payload() {
                                    Statement::While { body, .. }
                                    | Statement::Loop { body, .. }
                                    | Statement::For { body, .. } => *body,
                                    _ => return false,
                                };
                                self.parsed.ast().statements().get(body).is_ok_and(|body| {
                                    span_contains(argument.span(), body.span())
                                        && strictly_contains(body.span(), candidate.span())
                                })
                            })
                    }
                    _ => false,
                }
            })
    }
}
