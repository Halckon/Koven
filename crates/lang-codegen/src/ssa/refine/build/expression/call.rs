//! Call evaluation, delivery and cleanup in the refined CFG.
use super::super::container::narrowed_owner::MutationOwner;
use super::{nullable_argument::WhenArgument, *};
use lang_frontend::{name_resolution::UnitSymbolId, type_checking::BuiltinType};

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn call(
        &mut self,
        expression: ExpressionId,
        arguments: &[CallArgument],
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let call = self.unit(expression);
        #[cfg(test)]
        let identity_site = self
            .inputs
            .source_plan
            .staged_identity_body(self.inputs.source_token)
            .is_some_and(|(authored, worker)| !worker && authored.source.ingress == call);
        macro_rules! identity_checkpoint {
            ($stage:literal) => {
                #[cfg(test)]
                if identity_site {
                    eprintln!("RCB05 actual ingress {call:?} {span:?} stage={}", $stage);
                }
            };
        }
        identity_checkpoint!("enter");
        let descriptor = self
            .inputs
            .typed
            .call(call)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
            .clone();
        identity_checkpoint!("descriptor");
        if descriptor.arguments().len() != arguments.len() {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        if descriptor.receiver().is_none() {
            self.require_linked_borrow_return(call, arguments, span)?;
        }
        if let Some(receipt) = self.inputs.owned.pending_owned_callable_at(call).cloned() {
            return self.lower_pending_owned_prefix(expression, &receipt, span);
        }
        if let Some(receipt) = self.inputs.owned.callback_cleanup(call).cloned() {
            return self.lower_callback_prefix(expression, &receipt, span);
        }
        if let Some(receipt) = self.inputs.owned.named_callable_cleanup(call).cloned() {
            return self.lower_named_callable(expression, &receipt, span);
        }
        if let Some(receipt) = self.inputs.owned.computed_callee_cleanup(call).cloned() {
            return self.lower_computed_callee(expression, &receipt, span);
        }
        if let Some(receiver) =
            crate::ssa::lowering_support::non_completing_call_receiver(self.inputs.typed, call)
        {
            if receiver.source_unit() != self.inputs.source_unit {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
            if self.expression(receiver.expression())? != Lowered::Diverged {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            for argument in arguments {
                self.unreachable_drop_scopes.push(self.span(argument.value));
            }
            return Ok(Lowered::Diverged);
        }
        let receiver = descriptor
            .receiver()
            .and_then(|receiver| self.inputs.concrete(receiver.ty()));
        if let Some((operand, builtin)) = crate::ssa::lowering_support::builtin_display_call(
            self.inputs.typed,
            &descriptor,
            receiver,
        ) {
            if operand.source_unit() != self.inputs.source_unit {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
            let operand = operand.expression();
            if builtin == BuiltinType::String {
                let receiver =
                    receiver.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                return self.clone_borrowed_string(expression, operand, receiver, span);
            }
            let Some(value) = self.required(operand)? else {
                return Ok(Lowered::Diverged);
            };
            let string = self.ssa_type(self.expression_type(expression)?, span)?;
            let result = self.value(
                ROp::StringFromScalar { scalar: value },
                EntityType::Value(string),
                span,
            )?;
            self.drops(UnitDropPoint::CallReturn(call))?;
            return Ok(Lowered::Value(result));
        }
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
        let prepared_callee = if descriptor.target() == UnitCallTarget::FunctionValue {
            let Some(prepared) = self.prepare_callable_callee(expression, span)? else {
                for argument in arguments {
                    self.unreachable_drop_scopes.push(self.span(argument.value));
                }
                return Ok(Lowered::Diverged);
            };
            Some(prepared)
        } else {
            None
        };
        let mut receiver_reads = Vec::new();
        let mut receiver = if is_extension {
            None
        } else {
            self.receiver_before_arguments(call, &descriptor, &mut receiver_reads, span)?
        };
        if let Some(super::super::receiver::Receiver::Ready { ref loans, .. }) = receiver {
            self.pending_call_loans.extend(loans.iter().copied());
        }
        let ext_offset = usize::from(is_extension);
        let mut call_args = Vec::with_capacity(arguments.len() + ext_offset);
        if is_extension
            && let Some(rec) = descriptor.receiver()
            && let lang_frontend::type_checking::UnitCallReceiverOrigin::Expression(expression) =
                rec.origin()
            && expression.source_unit() == self.inputs.source_unit
        {
            call_args.push((
                0,
                expression.expression(),
                self.span(expression.expression()),
                rec.mode(),
                rec.ty(),
            ));
        }
        let mut sorted_args: Vec<_> = descriptor.arguments().iter().collect();
        sorted_args.sort_by_key(|argument| argument.argument_index());
        for argument in sorted_args {
            let call_argument = arguments
                .get(argument.argument_index())
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            call_args.push((
                argument.parameter_index() + ext_offset,
                call_argument.value,
                call_argument.span,
                argument.mode(),
                argument.parameter_type(),
            ));
        }
        let scoped_site = self
            .inputs
            .source_plan
            .scoped_site(self.inputs.source_token, call);
        let mut direct_capture = None;
        let mut forward = None;
        let mut scoped_payloads = [None; 2];
        let mut lowered_slots: Vec<Option<Slot>> = vec![None; call_args.len()];
        let mut loans = Vec::new();
        let mut writebacks = Vec::new();
        let mut narrowed_receiver = None;
        let mut narrowed_owners = Vec::new();
        let mut field_owners = Vec::new();
        let mut reserved_inout = Vec::new();
        let mut reserved_elements = Vec::new();
        let mut deferred_null_values = Vec::new();
        let mut view_reads = Vec::new();
        let mut delivered = Vec::new();
        let prefix_only = self
            .inputs
            .source_plan
            .call_site(self.inputs.source_token, call)
            .is_some_and(|site| site.dispatch_key().is_none());
        let mut call_args = call_args.into_iter();
        identity_checkpoint!("before-operand");
        while let Some((param_slot, value_expression, call_arg_span, mode, parameter_type)) =
            call_args.next()
        {
            if self
                .inputs
                .typed
                .expression_falls_through(self.unit(value_expression))
                == Some(false)
            {
                if self.expression(value_expression)? != Lowered::Diverged {
                    return Err(error(LoweringErrorKind::InvalidModel, call_arg_span));
                }
                for (_, skipped, ..) in call_args {
                    self.unreachable_drop_scopes.push(self.span(skipped));
                }
                return Ok(Lowered::Diverged);
            }
            if let Some((target, slots, suffix)) =
                self.direct_forward(call, value_expression, param_slot)?
            {
                // The callback formal goes on, unchanged, to a helper's private
                // variant: its capture loans stand in for the view argument.
                if forward.is_some()
                    || call_args.len() != usize::from(suffix.is_some())
                    || (suffix.is_some() && (param_slot != 0 || prefix_only))
                    || !reserved_inout.is_empty()
                    || !deferred_null_values.is_empty()
                    || mode != ParameterMode::Borrow
                    || scoped_site.is_some()
                {
                    return Err(error(LoweringErrorKind::UnsupportedNode, call_arg_span));
                }
                if let Some(suffix) = suffix {
                    let loan = self.lower_non_last_forward_suffix(
                        expression,
                        value_expression,
                        call_args.next(),
                        &suffix,
                    )?;
                    lowered_slots[1] = Some(loan);
                    loans.push(loan);
                    self.pending_call_loans.push(loan);
                }
                forward = Some((param_slot, target, slots));
                continue;
            }
            if let Some(route) =
                self.inputs
                    .direct_capture_argument(call, self.unit(value_expression), param_slot)
            {
                if direct_capture.is_some()
                    || call_args.len() != 0
                    || !reserved_inout.is_empty()
                    || !deferred_null_values.is_empty()
                    || mode != ParameterMode::Borrow
                    || scoped_site.is_some()
                {
                    return Err(error(LoweringErrorKind::UnsupportedNode, call_arg_span));
                }
                direct_capture = Some(self.open_direct_capture_call(
                    route,
                    param_slot,
                    self.span(value_expression),
                )?);
                continue;
            }
            if !descriptor.prints_line()
                && let Some(argument) = self.nullable_when_argument(
                    expression,
                    value_expression,
                    mode,
                    parameter_type,
                    call_arg_span,
                )?
            {
                let slot = match argument {
                    WhenArgument::Shared(loan) => {
                        view_reads.push(value_expression);
                        loan
                    }
                    WhenArgument::SharedReborrow(loan) => {
                        view_reads.push(value_expression);
                        loans.push(loan);
                        self.pending_call_loans.push(loan);
                        loan
                    }
                    WhenArgument::Taken(value) => {
                        delivered.push(value_expression);
                        value
                    }
                };
                lowered_slots[param_slot] = Some(slot);
                continue;
            }
            if let Some(kind) = self.reserved_element(call, value_expression, mode, parameter_type)
            {
                let Some(element) =
                    self.reserve_element(value_expression, param_slot, kind, call_arg_span)?
                else {
                    for (_, skipped, ..) in call_args {
                        self.unreachable_drop_scopes.push(self.span(skipped));
                    }
                    return Ok(Lowered::Diverged);
                };
                if mode == ParameterMode::Borrow {
                    view_reads.push(value_expression);
                }
                reserved_elements.push(element);
                continue;
            }
            if mode == ParameterMode::Inout {
                if let Some(element) =
                    self.inputs
                        .inout_array_element_argument(call, value_expression, parameter_type)
                {
                    let target = self.ssa_type(self.c(parameter_type), call_arg_span)?;
                    let Some(loan) =
                        self.borrow_exclusive_container_element(element, target, call_arg_span)?
                    else {
                        return Ok(Lowered::Diverged);
                    };
                    lowered_slots[param_slot] = Some(loan);
                    loans.push(loan);
                    self.pending_call_loans.push(loan);
                    continue;
                }
                if self.inputs.is_field_projection(value_expression)
                    || self.move_only(self.c(parameter_type))
                {
                    // Frontend facts already prove exclusive access during the remaining
                    // arguments. Materialize storage only in the actual call block.
                    reserved_inout.push((param_slot, value_expression, parameter_type));
                    continue;
                }
                let (loan, writeback) = self.inout_argument(value_expression)?;
                lowered_slots[param_slot] = Some(loan);
                if let Some(writeback) = writeback {
                    loans.push(loan);
                    self.pending_call_loans.push(loan);
                    writebacks.push(writeback);
                }
                continue;
            }
            if mode == ParameterMode::Borrow
                && let Some(loan) = self.lower_member_entry_scalar_argument(
                    call,
                    value_expression,
                    parameter_type,
                    call_arg_span,
                )?
            {
                loans.push(loan);
                self.pending_call_loans.push(loan);
                lowered_slots[param_slot] = Some(loan);
                continue;
            }
            if mode == ParameterMode::Borrow
                && let Some((loan, mut created)) = self.lower_conditional_list_argument(
                    call,
                    value_expression,
                    parameter_type,
                    call_arg_span,
                )?
            {
                created.push(loan);
                loans.extend(created.iter().copied());
                self.pending_call_loans.extend(created);
                lowered_slots[param_slot] = Some(loan);
                continue;
            }
            if mode == ParameterMode::Borrow
                && let Some((loan, created)) = self.lower_nested_borrow_argument(
                    call,
                    value_expression,
                    parameter_type,
                    call_arg_span,
                )?
            {
                loans.extend(created.iter().copied());
                loans.push(loan);
                self.pending_call_loans.extend(created);
                self.pending_call_loans.push(loan);
                lowered_slots[param_slot] = Some(loan);
                continue;
            }
            if mode == ParameterMode::Borrow
                && let Some((loan, created)) = self.lower_temporary_field_argument(
                    call,
                    value_expression,
                    parameter_type,
                    call_arg_span,
                )?
            {
                loans.extend(created.iter().copied());
                self.pending_call_loans.extend(created);
                lowered_slots[param_slot] = Some(loan);
                continue;
            }
            if mode == ParameterMode::Borrow
                && let Some((loan, created, read_expr)) = self
                    .lower_exact_conditional_range_argument(
                        call,
                        value_expression,
                        self.c(parameter_type),
                        call_arg_span,
                    )?
            {
                loans.extend(created.iter().copied());
                self.pending_call_loans.extend(created);
                lowered_slots[param_slot] = Some(loan);
                view_reads.extend(read_expr);
                continue;
            }
            if mode == ParameterMode::Borrow
                && let Some((loan, created, read_expr)) = self.lower_short_range_argument(
                    value_expression,
                    self.c(parameter_type),
                    call_arg_span,
                )?
            {
                loans.extend(created.iter().copied());
                self.pending_call_loans.extend(created);
                lowered_slots[param_slot] = Some(loan);
                view_reads.extend(read_expr);
                continue;
            }
            if mode == ParameterMode::Borrow
                && let Some(&view) = self.inputs.views.get(&self.c(parameter_type))
            {
                // ADR-0034: a Borrow function parameter receives a callable view.
                let (lent, created, read_argument) =
                    self.callable_argument(value_expression, view, span)?;
                loans.extend(created.iter().copied());
                self.pending_call_loans.extend(created);
                lowered_slots[param_slot] = Some(lent);
                view_reads.extend(read_argument);
                continue;
            }
            if mode == ParameterMode::Borrow
                && let Some(loan) =
                    self.borrowed_move_only_loan(value_expression, self.c(parameter_type))?
            {
                self.binding_consumer_argument(call, value_expression, loan, call_arg_span)?;
                self.child_consumer_argument(call, value_expression, loan, call_arg_span)?;
                lowered_slots[param_slot] = Some(loan);
                view_reads.push(value_expression);
                continue;
            }
            if mode == ParameterMode::Borrow
                && let Some((loan, created, reads)) = self.borrowed_box_call_loan(
                    call,
                    value_expression,
                    self.c(parameter_type),
                    call_arg_span,
                )?
            {
                loans.extend(created.iter().copied());
                self.pending_call_loans.extend(created);
                lowered_slots[param_slot] = Some(loan);
                view_reads.extend(reads);
                view_reads.push(value_expression);
                continue;
            }
            let lent_type = self.inputs.lent_borrow_type(
                call,
                self.unit(value_expression),
                self.c(parameter_type),
            );
            if mode == ParameterMode::Borrow
                && let Some((loan, mut created, field_receiver)) =
                    self.borrowed_string_field_loan(value_expression, lent_type, span)?
            {
                let loan =
                    self.widen_lent_view(loan, lent_type, parameter_type, &mut created, span)?;
                loans.extend(created.iter().copied());
                self.pending_call_loans.extend(created);
                lowered_slots[param_slot] = Some(loan);
                view_reads.extend(field_receiver);
                view_reads.push(value_expression);
                continue;
            }
            if mode == ParameterMode::Borrow
                && let Some(access) = self.inputs.box_value_argument(
                    expression,
                    value_expression,
                    self.c(parameter_type),
                )
            {
                let (loan, created, reads) = self.box_value_call_loan(access, call_arg_span)?;
                loans.extend(created.iter().copied());
                self.pending_call_loans.extend(created);
                view_reads.extend(reads);
                view_reads.push(value_expression);
                lowered_slots[param_slot] = Some(loan);
                continue;
            }
            if mode == ParameterMode::Borrow
                && let Some((loan, created, rc_receiver)) =
                    self.borrowed_rc_payload_loan(value_expression, self.c(parameter_type), span)?
            {
                loans.extend(created.iter().copied());
                self.pending_call_loans.extend(created);
                lowered_slots[param_slot] = Some(loan);
                view_reads.extend(rc_receiver);
                view_reads.push(value_expression);
                continue;
            }
            if mode == ParameterMode::Borrow
                && let Some((loan, mut created, elem_arg)) =
                    self.borrowed_container_element_loan(value_expression, lent_type, span)?
            {
                let loan =
                    self.widen_lent_view(loan, lent_type, parameter_type, &mut created, span)?;
                loans.extend(created.iter().copied());
                self.pending_call_loans.extend(created);
                lowered_slots[param_slot] = Some(loan);
                view_reads.extend(elem_arg);
                continue;
            }
            if mode == ParameterMode::Borrow
                && let Some((view, local)) =
                    self.nullable_place_argument(expression, value_expression, parameter_type)?
            {
                loans.extend(local);
                loans.push(view);
                self.pending_call_loans.extend(local);
                self.pending_call_loans.push(view);
                lowered_slots[param_slot] = Some(view);
                view_reads.push(value_expression);
                continue;
            }
            if mode == ParameterMode::Borrow
                && let Some(view) = self.narrowed_view(value_expression)?
            {
                // A MoveOnly non-null use borrows through the condition's proof view.
                lowered_slots[param_slot] = Some(view);
                view_reads.push(value_expression);
                continue;
            }
            if mode == ParameterMode::Borrow
                && let Some(loan) =
                    self.reborrow_call_argument(expression, value_expression, parameter_type)?
            {
                loans.push(loan);
                self.pending_call_loans.push(loan);
                lowered_slots[param_slot] = Some(loan);
                continue;
            }
            if mode == ParameterMode::Value
                && let Some(value) = self.narrowed_owner_argument(
                    call,
                    value_expression,
                    parameter_type,
                    call_arg_span,
                )?
            {
                lowered_slots[param_slot] = Some(value);
                delivered.push(value_expression);
                continue;
            }
            let saved_expected = self.expected_nullable;
            if matches!(
                self.inputs.typed.types().get(self.c(parameter_type)),
                Some(UnitTypeKind::Nullable(_))
            ) {
                self.expected_nullable = self.ssa_type(self.c(parameter_type), span).ok();
            } else {
                self.expected_nullable = None;
            }
            let omit_unit = prefix_only
                && crate::ssa::lowering_support::unit_argument_in_nondispatching_call(
                    self.inputs.typed,
                    self.inputs.owned,
                    &descriptor,
                    mode,
                    self.c(parameter_type),
                    self.expression_type_of(self.unit(value_expression)),
                );
            if omit_unit {
                let result = self.expression(value_expression);
                self.expected_nullable = saved_expected;
                match result? {
                    Lowered::Unit => continue,
                    Lowered::Diverged => {
                        for (_, skipped, ..) in call_args {
                            self.unreachable_drop_scopes.push(self.span(skipped));
                        }
                        return Ok(Lowered::Diverged);
                    }
                    Lowered::Value(_) => {
                        return Err(error(LoweringErrorKind::InvalidModel, call_arg_span));
                    }
                }
            }
            let completed_unit = self.inputs.completed_unit_argument(
                &descriptor,
                self.unit(value_expression),
                self.c(parameter_type),
                mode,
            );
            let value = if completed_unit {
                self.required_unit(value_expression)
            } else {
                self.required(value_expression)
            };
            self.expected_nullable = saved_expected;
            let Some(value) = value? else {
                for (_, skipped, ..) in call_args {
                    self.unreachable_drop_scopes.push(self.span(skipped));
                }
                return Ok(Lowered::Diverged);
            };
            identity_checkpoint!("actual-operand-evaluated");
            match mode {
                ParameterMode::Value => {
                    let parameter = self.c(parameter_type);
                    if self.move_only(parameter)
                        && matches!(
                            self.inputs.typed.types().get(parameter),
                            Some(UnitTypeKind::Nullable(_))
                        )
                        && crate::ssa::lowering_support::is_null_only(
                            self.inputs.typed,
                            self.expression_type(value_expression)?,
                        )
                    {
                        let target = self.ssa_type(parameter, call_arg_span)?;
                        if self.body.slots[value.0] != EntityType::Value(target) {
                            // The operand was evaluated, but its owning wrapper belongs to the call edge.
                            deferred_null_values.push((param_slot, target, call_arg_span));
                            continue;
                        }
                    }
                    let mut value = self.adapt(value, value_expression, parameter)?;
                    value = self.snapshot_binding_if_name(value_expression, value)?;
                    if let Some(physical) = self.inputs.staged_identity_ingress(
                        call,
                        self.unit(value_expression),
                        param_slot,
                        mode,
                        parameter,
                    ) && (self.body.slots.get(value.0) != Some(&EntityType::Value(physical))
                        || prefix_only)
                    {
                        return Err(error(LoweringErrorKind::MissingFact, call_arg_span));
                    }
                    if scoped_site.is_some_and(|site| site.at(param_slot).is_some()) {
                        let fail = || error(LoweringErrorKind::UnsupportedNode, call_arg_span);
                        let (root, callable) = self
                            .inputs
                            .scoped_owned_delivery(
                                &descriptor,
                                self.unit(value_expression),
                                param_slot,
                            )
                            .ok_or_else(fail)?;
                        if self.bindings.get(&root) != Some(&value)
                            || self.body.slots.get(value.0) != Some(&EntityType::Value(callable))
                            || !self
                                .inputs
                                .scoped_snapshot_pack_layout(call, param_slot, callable, self.types)
                            || prefix_only
                        {
                            return Err(fail());
                        }
                        let carrier = self.types.scoped_owner_type.ok_or_else(fail)?;
                        if scoped_payloads[param_slot]
                            .replace((value, carrier))
                            .is_some()
                        {
                            return Err(fail());
                        }
                    }
                    if self
                        .inputs
                        .source_plan
                        .thin_owned_site(self.inputs.source_token, call)
                        .is_some()
                    {
                        let missing = || error(LoweringErrorKind::MissingFact, call_arg_span);
                        let operand = self.unit(value_expression);
                        let physical = if let Some(formal) = self
                            .inputs
                            .thin_owned_forward_argument(&descriptor, operand, param_slot)
                        {
                            if self.pending_symbol(operand) != Some(formal)
                                || self.bindings.get(&formal) != Some(&value)
                                || self.temporaries.contains_key(&operand)
                            {
                                return Err(missing());
                            }
                            let Some(EntityType::Value(physical)) = self.body.slots.get(value.0)
                            else {
                                return Err(missing());
                            };
                            *physical
                        } else {
                            if self.temporaries.get(&operand) != Some(&value) {
                                return Err(missing());
                            }
                            self.inputs
                                .thin_owned_argument(&descriptor, operand, param_slot)
                                .ok_or_else(missing)?
                        };
                        if prefix_only
                            || self.body.slots.get(value.0) != Some(&EntityType::Value(physical))
                            || !matches!(
                                self.types.ssa_types.get(physical.index()),
                                Some(crate::ssa::model::SsaTypeKind::FunctionPointer { .. })
                            )
                        {
                            return Err(missing());
                        }
                    }
                    // Delivered at the call: a later argument's jump still drops it.
                    self.repoint_temporary(value_expression, value);
                    delivered.push(value_expression);
                    lowered_slots[param_slot] = Some(value);
                    identity_checkpoint!("value-physical-and-delivery-slot");
                }
                ParameterMode::Borrow => {
                    let loan = self.named_argument_loan(
                        call,
                        value_expression,
                        value,
                        parameter_type,
                        call_arg_span,
                        span,
                    )?;
                    loans.push(loan);
                    self.pending_call_loans.push(loan);
                    lowered_slots[param_slot] = Some(loan);
                }
                ParameterMode::Inout => {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                }
            }
        }
        for (param_slot, expression, parameter_type) in reserved_inout {
            if let Some(field) = self
                .inputs
                .owned_inout_field(call, expression, parameter_type)
            {
                let loan = self.borrow_inout_field(field, &mut narrowed_owners)?;
                lowered_slots[param_slot] = Some(loan);
                loans.push(loan);
                continue;
            }
            if self.inputs.is_field_projection(expression) {
                let path = self.nested_owner_loans(expression, self.span(expression))?;
                lowered_slots[param_slot] = path.last().map(|leaf| leaf.loan);
                field_owners.extend(path);
                continue;
            }
            let (loan, writeback) = self.inout_argument(expression)?;
            lowered_slots[param_slot] = Some(loan);
            if let Some(writeback) = writeback {
                loans.push(loan);
                writebacks.push(writeback);
            }
        }
        let (elements, containers) =
            self.lend_elements(call, reserved_elements, &mut receiver, &mut lowered_slots)?;
        field_owners.extend(elements);
        for (param_slot, nullable, span) in deferred_null_values {
            lowered_slots[param_slot] = Some(self.value(
                ROp::NullableNull { nullable },
                EntityType::Value(nullable),
                span,
            )?);
        }
        let spliced = direct_capture
            .as_ref()
            .map(|capture| (capture.parameter, capture.slots.as_slice()))
            .or_else(|| {
                forward
                    .as_ref()
                    .map(|(slot, _, slots)| (*slot, slots.as_slice()))
            });
        let lowered = if let Some((parameter, slots)) = spliced {
            let mut lowered = Vec::new();
            for (index, slot) in lowered_slots.into_iter().enumerate() {
                if index == parameter && slot.is_none() {
                    lowered.extend_from_slice(slots);
                } else {
                    lowered.push(slot.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?);
                }
            }
            lowered
        } else {
            lowered_slots
                .into_iter()
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
        };
        identity_checkpoint!("all-slots");
        for value_expression in delivered {
            let relayed = self.inputs.thin_owned_forward_argument(
                &descriptor,
                self.unit(value_expression),
                0,
            );
            self.deliver(value_expression);
            if relayed.is_some_and(|formal| !self.dead.contains(&formal)) {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
        }
        identity_checkpoint!("delivered");
        let mut receiver_loans = Vec::new();
        let mut invoked_callee = None;
        let return_type = self.c(descriptor.return_type());
        let result = if descriptor.target() == UnitCallTarget::FunctionValue {
            let prepared =
                prepared_callee.ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
            let (result, callee) =
                self.invoke_prepared_callable(expression, prepared, lowered, return_type, span)?;
            if result == Lowered::Diverged {
                return Ok(result);
            }
            invoked_callee = callee;
            result
        } else if descriptor.aborts() {
            let [message] = lowered.as_slice() else {
                return Err(error(LoweringErrorKind::MissingFact, span));
            };
            self.terminate(RTerm::Abort(RAbort::Error { message: *message }), span)?;
            return Ok(Lowered::Diverged);
        } else if let Some(kind) = descriptor.text_primitive() {
            self.text_primitive_call(expression, kind, &lowered, span)?
        } else if descriptor.prints_line() {
            let [loan] = lowered.as_slice() else {
                return Err(error(LoweringErrorKind::MissingFact, span));
            };
            self.push(ROp::PrintString { value: *loan }, Vec::new(), span)?;
            Lowered::Unit
        } else {
            if !matches!(
                descriptor.target(),
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
            ) {
                return Err(error(LoweringErrorKind::UnsupportedNode, span));
            }
            let resolved = self
                .inputs
                .source_plan
                .call_site(self.inputs.source_token, call)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let key = resolved
                .dispatch_key()
                .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
            let callee = self
                .inputs
                .function_ids
                .get(key)
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let callee = direct_capture
                .as_ref()
                .map_or(callee, |capture| capture.route.worker);
            let callee = forward.as_ref().map_or(callee, |(_, target, _)| *target);
            let (receiver, r_loans) = match receiver {
                Some(receiver) => {
                    let active = self.receiver_at_call(receiver, span)?;
                    writebacks.extend(active.writeback);
                    narrowed_receiver = active.narrowed;
                    (Some(active.operand), active.loans)
                }
                None => (None, Vec::new()),
            };
            receiver_loans = r_loans;
            let lowered = if let Some(site) = scoped_site {
                let mut lowered = lowered;
                let owners = site.owners();
                let rhs = site.argument_ordinal(0) == Some(1);
                let shape_matches = if rhs {
                    owners == 1
                        && matches!(lowered.as_slice(), [list, _, _] if matches!(self.body.slots[list.0], EntityType::Value(_)))
                } else {
                    matches!((owners, lowered.len()), (1, 1 | 2) | (2, 3))
                };
                let flags = lowered.get(if rhs { 2 } else { owners });
                if !shape_matches
                    || flags.is_some_and(|slot| {
                        !matches!(
                            self.body.slots[slot.0],
                            EntityType::Loan {
                                kind: crate::ssa::model::LoanKind::Shared,
                                ..
                            }
                        )
                    })
                    || receiver.is_some()
                    || !self.is_unit(return_type)
                    || !receiver_loans.is_empty()
                    || !writebacks.is_empty()
                    || key.is_specialized()
                {
                    return Err(error(LoweringErrorKind::UnsupportedNode, span));
                }
                for logical in 0..owners {
                    let fail = || error(LoweringErrorKind::UnsupportedNode, span);
                    let index = site.argument_ordinal(logical).ok_or_else(fail)?;
                    let Some((payload, carrier)) = scoped_payloads
                        .get(index)
                        .copied()
                        .flatten()
                        .filter(|(payload, _)| lowered.get(index) == Some(payload))
                    else {
                        return Err(error(LoweringErrorKind::UnsupportedNode, span));
                    };
                    // All argument evaluation and lexical delivery precede this
                    // adjacent pack run. No user operation may split it.
                    lowered[index] = self.value(
                        ROp::PackScopedOwningCallable { payload },
                        EntityType::Value(carrier),
                        span,
                    )?;
                }
                lowered
            } else {
                lowered
            };
            let op = ROp::DirectCall {
                callee,
                receiver,
                arguments: lowered,
            };
            if self.is_nothing(return_type) {
                self.push(op, Vec::new(), span)?;
                self.terminate(RTerm::Unreachable, span)?;
                return Ok(Lowered::Diverged);
            }
            if self.is_unit(return_type) {
                self.owner_unit_call(call, op, span)?;
                Lowered::Unit
            } else if let Some(&callable) = self.inputs.callable_returns.get(&callee) {
                Lowered::Value(self.value(op, EntityType::Value(callable), span)?)
            } else {
                Lowered::Value(self.typed_value(op, expression)?)
            }
        };
        identity_checkpoint!("call-result");
        for loan in loans.into_iter().rev() {
            self.end_short_call_loan(loan, span)?;
            self.pending_call_loans.retain(|&active| active != loan);
        }
        for owner in field_owners.into_iter().rev() {
            self.end_owner_loan(owner, span)?;
        }
        for loan in receiver_loans.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
            self.pending_call_loans.retain(|&active| active != loan);
        }
        for container in containers.into_iter().rev() {
            self.end_owner_loan(container, span)?;
        }
        for writeback in writebacks {
            self.write_back(writeback)?;
        }
        for owner in narrowed_receiver
            .into_iter()
            .chain(narrowed_owners.into_iter().map(|(_, owner)| owner))
        {
            self.finish_mutation(owner, span)?;
        }
        if let Some(callee) = invoked_callee {
            self.drops(UnitDropPoint::AfterExpression(self.unit(callee)))?;
        }
        if let Some(capture) = direct_capture {
            self.finish_direct_capture_call(capture, span)?;
        } else {
            self.drops(UnitDropPoint::CallReturn(call))?;
        }
        for read in receiver_reads {
            self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
        }
        if let Some(receiver_desc) = descriptor.receiver()
            && receiver_desc.mode() != ParameterMode::Value
            && let lang_frontend::type_checking::UnitCallReceiverOrigin::Expression(receiver_expr) =
                receiver_desc.origin()
            && receiver_expr.source_unit() == self.inputs.source_unit
        {
            self.drops(UnitDropPoint::AfterExpression(receiver_expr))?;
        }
        for argument in view_reads {
            if !self.nullable_when_observe_drops(argument)? {
                self.drops(UnitDropPoint::AfterExpression(self.unit(argument)))?;
            }
        }
        identity_checkpoint!("finished");
        Ok(result)
    }

    /// Direct heap fields are already stored in place and need no local snapshot writeback.
    pub(in crate::ssa::refine::build) fn borrow_inout_field(
        &mut self,
        field: crate::ssa::refine::inout_field::InoutField,
        narrowed: &mut Vec<(UnitSymbolId, MutationOwner)>,
    ) -> Result<Slot, LoweringError> {
        let span = field.begin;
        let held = narrowed.iter().find(|(symbol, _)| *symbol == field.owner);
        let owner = if let Some((_, owner)) = held {
            owner.slot
        } else if let Some(receiver) = field.narrowed {
            let owner = self.mutation_owner(receiver, field.owner, span)?;
            narrowed.push((field.owner, owner));
            owner.slot
        } else {
            self.end_views_of(field.owner, span)?;
            self.forget_narrowing(field.owner);
            *self
                .bindings
                .get(&field.owner)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
        };
        let index = *self
            .types
            .field_indices
            .get(&(field.owner_ty, field.field))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let target = self.ssa_type(field.target, span)?;
        self.borrow_owned_heap_field(owner, index, target, span)
    }
}
