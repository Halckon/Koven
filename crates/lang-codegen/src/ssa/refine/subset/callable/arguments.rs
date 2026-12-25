//! Admission for arguments on a checked ordinary call site.
use super::*;

impl Checker<'_, '_> {
    /// Arguments are plain expressions, except that a Borrow argument may be a MoveOnly
    /// non-null name read through its proof view.
    pub(in crate::ssa::refine::subset) fn arguments(
        &mut self,
        call: ExpressionId,
        values: &[ExpressionId],
    ) -> bool {
        self.arguments_at(call, values, None)
    }

    pub(in crate::ssa::refine::subset) fn arguments_at(
        &mut self,
        call: ExpressionId,
        values: &[ExpressionId],
        iteration: Option<&lang_frontend::ownership_checking::UnitIterationOwnershipPlan>,
    ) -> bool {
        self.arguments_with_nested_range(call, values, iteration, &[])
    }

    pub(in crate::ssa::refine::subset) fn arguments_with_nested_range(
        &mut self,
        call: ExpressionId,
        values: &[ExpressionId],
        iteration: Option<&lang_frontend::ownership_checking::UnitIterationOwnershipPlan>,
        nested: &[lang_frontend::ownership_checking::BorrowSourceLoan<
            lang_frontend::type_checking::UnitExpressionId,
        >],
    ) -> bool {
        let Some(descriptor) = self.inputs.typed.call(self.id(call)) else {
            return false;
        };
        let is_extension = self.is_extension_call(descriptor);
        let prefix_only = self.inputs.owned.call_may_dispatch(self.id(call)) == Some(false);
        let mut modes: Vec<_> = descriptor
            .arguments()
            .iter()
            .map(|argument| {
                (
                    Some(argument.argument_index()),
                    argument.mode(),
                    self.c(argument.parameter_type()),
                    argument.parameter_index(),
                )
            })
            .collect();
        let mut extension_rec = None;
        if is_extension
            && let Some(receiver) = descriptor.receiver()
            && let lang_frontend::type_checking::UnitCallReceiverOrigin::Expression(expression) =
                receiver.origin()
            && expression.source_unit() == self.inputs.source_unit
        {
            extension_rec = Some(expression.expression());
            modes.insert(0, (None, receiver.mode(), self.c(receiver.ty()), 0));
        }
        let mut reaches_operand = true;
        let admitted = modes
            .into_iter()
            .all(|(index, mode, parameter, parameter_index)| {
                if !reaches_operand {
                    return true;
                }
                let Some(value) = index.map_or(extension_rec, |i| values.get(i).copied()) else {
                    return false;
                };
                if let Some((source, rest)) = nested.split_first()
                    && index == Some(0)
                {
                    return mode == ParameterMode::Borrow
                        && self.id(value) == source.call()
                        && self.expression_type(value) == Some(parameter)
                        && self.result_call_with_sources(value, *source, rest);
                }
                if mode == ParameterMode::Borrow
                    && self.string_when_arguments.contains(&self.id(value))
                {
                    return true;
                }
                if descriptor.prints_line()
                    && mode == ParameterMode::Borrow
                    && self.string(parameter)
                    && let Some(admitted) = self.string_proof_operand(value)
                {
                    return admitted;
                }
                if descriptor.prints_line()
                    && mode == ParameterMode::Borrow
                    && self.string(parameter)
                    && self.checked_owned_string_print(self.id(call), self.id(value))
                {
                    let admitted = self.expression(value);
                    self.migrated |= admitted;
                    return admitted;
                }
                if let Some(admitted) = self.nullable_when_argument(call, value, mode, parameter) {
                    return admitted;
                }
                if mode == ParameterMode::Value
                    && self
                        .inputs
                        .thin_owned_argument(descriptor, self.id(value), parameter_index)
                        .is_some()
                {
                    return self.lambda_formation(value);
                }
                if mode == ParameterMode::Value
                    && let Some(formal) = self.inputs.thin_owned_forward_argument(
                        descriptor,
                        self.id(value),
                        parameter_index,
                    )
                {
                    return self.reference(value) == Some(formal) && self.known.contains(&formal);
                }
                if mode == ParameterMode::Inout {
                    return self.inout_argument(call, value, parameter);
                }
                if self.inputs.typed.expression_falls_through(self.id(value)) == Some(false) {
                    reaches_operand = false;
                    return self.expression(value);
                }
                if prefix_only && self.inputs.owned.call_argument_completed(self.id(value)) {
                    self.note_nullable(parameter);
                }
                if mode == ParameterMode::Borrow && self.view_function(parameter) {
                    if self
                        .inputs
                        .direct_capture_argument(
                            self.id(call),
                            self.id(value),
                            parameter_index + usize::from(is_extension),
                        )
                        .is_some()
                    {
                        return true;
                    }
                    return self.callable_argument(value);
                }
                if mode == ParameterMode::Borrow
                    && let Some((parent, _)) =
                        self.inputs
                            .temporary_field_argument(self.id(call), value, parameter)
                {
                    let ok = self
                        .expression_type(parent)
                        .is_some_and(|ty| self.class(ty))
                        && self.expression(parent);
                    if ok {
                        self.temporary_field_parents.insert(self.id(parent));
                    }
                    self.migrated |= ok;
                    return ok;
                }
                if mode == ParameterMode::Borrow
                    && iteration.is_none()
                    && let Some(carrier) = self
                        .inputs
                        .selected_continuing_range(self.id(call), self.id(value))
                {
                    return self.check_scoped_conditional_carrier(call, value, carrier, parameter);
                }
                if mode == ParameterMode::Borrow
                    && index == Some(1)
                    && iteration.is_none()
                    && let Some((_, _, list, source)) = self
                        .inputs
                        .selected_continuing_list(self.id(call), self.id(value))
                {
                    return self.check_conditional_list_argument(value, list, source, parameter);
                }
                if let Some(admitted) =
                    self.inline_range_operand(call, value, mode, parameter, iteration)
                {
                    return admitted;
                }
                if mode == ParameterMode::Borrow
                    && let Some((field, _, _)) =
                        self.inputs
                            .borrowed_box_operand(self.id(call), self.id(value), parameter)
                {
                    self.migrated = true;
                    return self.borrowed_cases.contains(&field.case);
                }
                if mode == ParameterMode::Borrow
                    && let Some(access) = self.inputs.box_value_argument(call, value, parameter)
                {
                    let accepted = self.storage_type(parameter)
                        && (access.borrowed() || self.expression(access.receiver));
                    self.migrated |= accepted;
                    return accepted;
                }
                if mode == ParameterMode::Borrow
                    && (self.nested_borrow_argument(call, value, parameter)
                        || self.short_range_argument(value, parameter)
                        || self.borrowed_move_only_name(value, parameter)
                        || self.borrowed_string_field(call, value, parameter)
                        || self.nested_local_string_argument(call, value, parameter)
                        || self.borrowed_rc_payload(call, value, parameter)
                        || self.borrowed_container_element(call, value, parameter))
                {
                    return true;
                }
                if mode == ParameterMode::Borrow
                    && self.named_nullable_place_argument(call, value, parameter)
                {
                    self.note_nullable(parameter);
                    return true;
                }
                if mode == ParameterMode::Borrow
                    && let Some(symbol) = self.direct_place_symbol(value)
                    && self.known.contains(&symbol)
                    && self
                        .inputs
                        .nullable_heap_place_borrow(
                            self.id(call),
                            self.id(value),
                            symbol,
                            parameter,
                        )
                        .is_some()
                    && self.storage_type(parameter)
                {
                    self.note_nullable(parameter);
                    return true;
                }
                // An active enum case name still carries its original root
                // storage on the authenticated, normal-return shared call.
                if mode == ParameterMode::Borrow
                    && let Some(symbol) =
                        self.inputs
                            .owned_active_enum_root_argument(self.id(call), value, parameter)
                {
                    let admitted = self.plain(value)
                        && self.known.contains(&symbol)
                        && self.reference(value) == Some(symbol)
                        && self.storage_type(parameter);
                    self.migrated |= admitted;
                    return admitted;
                }
                // A borrowed MoveOnly value is wrapped for a nullable parameter only when it is
                // a temporary whose drop obligation can move to the wrapper.
                if mode == ParameterMode::Borrow
                    && self.expression_type(value).is_some_and(|actual| {
                        actual != parameter && self.copyability_of(actual) != Copyability::Copyable
                    })
                    && self.inputs.typed.expression_category(self.id(value))
                        != Some(lang_frontend::type_checking::ExpressionCategory::Temporary)
                    && self
                        .inputs
                        .constant_owned
                        .is_none_or(|owned| owned.materialization_at(self.id(value)).is_none())
                {
                    return false;
                }
                if mode == ParameterMode::Borrow
                    && let Some(fact) = self
                        .inputs
                        .typed
                        .non_null_use(self.id(self.ungrouped(value)))
                    && self.copyability_of(self.c(fact.narrowed_type())) == Copyability::MoveOnly
                {
                    let root = self.ungrouped(value);
                    return self.c(fact.narrowed_type()) == parameter
                        && self.reference(root) == Some(fact.symbol())
                        && self.known.contains(&fact.symbol())
                        && self.view_symbols.contains(&fact.symbol())
                        && (!self.is_map_remove_symbol(fact.symbol())
                            || self.is_direct_statement_call(call));
                }
                if mode == ParameterMode::Value
                    && let Some(symbol) = self.inputs.narrowed_string_delivery(
                        self.id(call),
                        self.id(value),
                        parameter,
                    )
                {
                    return self.known.contains(&symbol) && self.view_symbols.remove(&symbol);
                }
                let admitted = self.expression(value);
                if admitted
                    && mode == ParameterMode::Borrow
                    && (self.wraps_string_borrow_argument(value, parameter)
                        || self.inputs.completed_unit_argument(
                            descriptor,
                            self.id(value),
                            parameter,
                            mode,
                        ))
                {
                    // The wrapper can be the caller's only nullable operation.
                    self.note_nullable(parameter);
                }
                admitted
            });
        if admitted && !self.migrated && iteration.is_none() && nested.is_empty() {
            self.migrated |= self.completed_direct_prefix_unwind(call, values).is_some();
        }
        admitted
    }
}
