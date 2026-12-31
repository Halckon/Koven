//! Admission of string interpolation operands by their selected Display target.
use super::*;

impl Checker<'_, '_> {
    pub(super) fn interpolation_operand(
        &mut self,
        operand: UnitExpressionId,
        target: UnitDisplayTarget,
    ) -> bool {
        if operand.source_unit() != self.inputs.source_unit {
            return false;
        }
        let expression = operand.expression();
        let Some((ty, enum_case)) = self.inputs.display_receiver_type(operand) else {
            return false;
        };
        let admitted = match self.inputs.builtin_display(target, ty) {
            builtin if let Some(ok) = self.element_operand(expression) => {
                ok && (builtin == Some(BuiltinType::String)
                    || self
                        .inputs
                        .source_plan
                        .display_site(self.inputs.source_token, operand)
                        .is_some())
            }
            Some(BuiltinType::String) => {
                self.borrowed_string_name(expression)
                    || self.borrowed_move_only_name(expression, ty)
                    || (self.inputs.interpolated_class_string_field(operand)
                        && self.interpolated_string_field(expression, ty))
                    || (target == UnitDisplayTarget::Builtin(BuiltinType::String)
                        && self
                            .inputs
                            .interpolated_owned_enum_string_payload(operand)
                            .is_some_and(|field| self.borrowed_enum_payload(field) == Some(true)))
                    || (self.inputs.owned.interpolation_operand_completes(operand) == Some(true)
                        && self
                            .inputs
                            .borrowed_case_field(self.id(self.ungrouped(expression)))
                            .is_some())
                    || self
                        .inputs
                        .rc_value_access(expression)
                        .is_some_and(|(root, payload)| {
                            let ok = self.string(payload)
                                && self.storage_type(payload)
                                && self.rc_operation_on_owner(root).is_some();
                            self.migrated |= ok;
                            ok
                        })
                    || self
                        .string_proof_operand(expression)
                        .unwrap_or_else(|| self.expression(expression))
            }
            Some(builtin)
                if matches!(
                    builtin,
                    BuiltinType::Boolean
                        | BuiltinType::Char
                        | BuiltinType::Float
                        | BuiltinType::Double
                ) || integer(builtin) =>
            {
                self.expression(expression)
            }
            _ if matches!(target, UnitDisplayTarget::Requirement(_)) => {
                self.inputs
                    .source_plan
                    .display_site(self.inputs.source_token, operand)
                    .is_some()
                    && self.nominal_display_operand(expression, ty, enum_case)
            }
            _ => false,
        };
        if admitted {
            self.interpolation_operands.insert(operand);
            let root = self.id(self.ungrouped(expression));
            if self
                .inputs
                .constant_owned
                .is_some_and(|owned| owned.materialization_at(root).is_some())
            {
                self.interpolation_operands.insert(root);
            }
        }
        admitted
    }

    fn nominal_display_operand(
        &mut self,
        expression: ExpressionId,
        ty: UnitTypeId,
        enum_case: bool,
    ) -> bool {
        let root = self.ungrouped(expression);
        if self.inputs.copyable_enum_display_payload(self.id(root), ty) {
            return self.expression(expression);
        }
        if let Some(payload) = self
            .inputs
            .owned_result_error_display_payload(self.id(root), ty)
        {
            return self.borrowed_enum_payload(payload) == Some(true);
        }
        if self
            .inputs
            .typed
            .aggregate_projection(self.id(root))
            .is_some_and(|projection| {
                projection.kind()
                    == lang_frontend::type_checking::UnitAggregateProjectionKind::Field
            })
        {
            return self.shared_field_read_type(expression, None) == Some(ty);
        }
        if enum_case {
            let name = self.ungrouped(expression);
            return self.borrowed_move_only_name(name, ty)
                || (self
                    .reference(name)
                    .and_then(|symbol| self.symbol_type(symbol))
                    == Some(ty)
                    && self.name(name));
        }
        self.borrowed_move_only_name(expression, ty)
            || self.interpolation_proof_operand(expression, ty)
            || self.expression(expression)
    }

    fn interpolation_proof_operand(&self, expression: ExpressionId, ty: UnitTypeId) -> bool {
        let root = self.ungrouped(expression);
        let id = self.id(root);
        self.inputs.scoped_when_use(id).is_none()
            && self.inputs.typed.non_null_use(id).is_some_and(|fact| {
                self.c(fact.narrowed_type()) == ty
                    && self.reference(root) == Some(fact.symbol())
                    && self.known.contains(&fact.symbol())
                    && self.view_symbols.contains(&fact.symbol())
            })
    }
}
