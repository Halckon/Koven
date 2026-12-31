use lang_frontend::{
    ownership_checking::UnitReceiverOwnershipKind, type_checking::UnitCallReceiverOrigin,
};

use super::{Checker, Copyability, ExpressionId, UnitTypeKind};

impl Checker<'_, '_> {
    pub(super) fn container_get_or_null(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.container_get_or_null(id) else {
            return false;
        };
        let receiver = descriptor.receiver();
        let index = descriptor.position().index();
        let container = self.c(descriptor.container_type());
        let element = self.c(descriptor.element_type());
        let result = self.c(descriptor.result_type());
        if descriptor.expression() != id
            || receiver.source_unit() != self.inputs.source_unit
            || index.is_some_and(|index| index.source_unit() != self.inputs.source_unit)
            || self
                .container_element(container)
                .or_else(|| self.range_view_element(container))
                != Some(element)
            || self.copyability_of(element) != Copyability::Copyable
            || self.expression_type_of(receiver) != Some(container)
            || self.expression_type(expression) != Some(result)
            || !matches!(self.kind(result), Some(UnitTypeKind::Nullable(inner))
                if result == element || self.c(*inner) == element)
            || !self.storage_type(result)
            || index.is_some_and(|index| !self.is_int_index(index.expression()))
        {
            return false;
        }
        let receiver_expression = receiver.expression();
        let source_ok = if self.range_view_element(container).is_some() {
            self.range_view_receiver(receiver_expression)
        } else if let Some((rc_root, payload)) = self.inputs.rc_value_access(receiver_expression) {
            payload == container
                && self.storage_type(payload)
                && self.rc_operation_on_owner(rc_root).is_some()
        } else if self
            .inputs
            .get_or_null_field_receiver(expression, receiver_expression)
        {
            self.shared_container_size_field(receiver_expression, container)
        } else if self
            .inputs
            .has_shared_field_operand_loan(expression, receiver_expression)
        {
            self.shared_field_read_type(receiver_expression, None) == Some(container)
        } else {
            self.named_container_binding(receiver_expression, container)
                .is_some()
                || self.narrowed_container(receiver_expression, container)
                || self.nested_container(receiver_expression)
                || self.expression(receiver_expression)
        };
        let ok = source_ok
            && index.is_none_or(|index| self.expression(index.expression()))
            && self.inputs.owned.receiver_facts().iter().any(|fact| {
                fact.call() == id
                    && fact.source() == UnitCallReceiverOrigin::Expression(receiver)
                    && fact.kind() == UnitReceiverOwnershipKind::SharedLoan
                    && self.c(fact.receiver_type()) == container
            });
        if ok {
            self.note_nullable(result);
            self.migrated = true;
        }
        ok
    }
}
