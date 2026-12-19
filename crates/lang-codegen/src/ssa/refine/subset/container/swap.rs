//! Subset admission for `Array<T>.swap(i, j)` and `MutableList<T>.swap(i, j)`.

use lang_frontend::{ast::ExpressionId, type_checking::ParameterMode};

use super::super::Checker;

impl Checker<'_, '_> {
    pub(super) fn container_swap(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.container_swap(id) else {
            return false;
        };
        let container_ty = self.c(descriptor.container_type());
        let element_ty = self.c(descriptor.element_type());
        let (receiver, first, second) = (
            descriptor.receiver(),
            descriptor.first_index(),
            descriptor.second_index(),
        );
        let ok = descriptor.expression() == id
            && descriptor.container().elements_are_mutable()
            && receiver.source_unit() == self.inputs.source_unit
            && first.source_unit() == self.inputs.source_unit
            && second.source_unit() == self.inputs.source_unit
            && self.container_element(container_ty) == Some(element_ty)
            && (self
                .named_container_binding(receiver.expression(), container_ty)
                .is_some_and(|symbol| self.parameter_mode(symbol) != Some(ParameterMode::Borrow))
                || self.mutable_field_projection(receiver.expression(), container_ty))
            && self.is_int_index(first.expression())
            && self.expression(first.expression())
            && self.is_int_index(second.expression())
            && self.expression(second.expression());
        self.migrated |= ok;
        ok
    }
}
