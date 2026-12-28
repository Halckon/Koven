//! `for` 来源位置的准入：对象字段与容器元素，顺序容器和 Map 共用。
use lang_frontend::{ownership_checking::UnitOwnershipPlace, type_checking::UnitCallTarget};

use super::*;

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn is_projected_source(&self, source: ExpressionId) -> bool {
        self.inputs.is_field_projection(source)
            || self
                .inputs
                .typed
                .element_place(self.id(self.ungrouped(source)))
                .is_some()
    }

    /// 来源就地共享借用。`place` 是所有权检查登记的位置，末步须与表达式一致；`this.xs`
    /// 以字段自身为根，`borrow val` 别名的字段只登记到所借的根。下标里的跳转会越过容器借用，仍按未实现处理。
    pub(in crate::ssa::refine::subset) fn projected_source(
        &mut self,
        source: ExpressionId,
        container_ty: UnitTypeId,
        place: &UnitOwnershipPlace,
    ) -> bool {
        let Some(field) = self
            .inputs
            .typed
            .aggregate_projection(self.id(self.ungrouped(source)))
        else {
            return place.element().is_some()
                && self.element_field_parent(source) == Some(container_ty);
        };
        place.elements().is_empty()
            && place
                .fields()
                .last()
                .is_none_or(|&last| last == field.field())
            && (self.borrowed_enum_payload(field) == Some(true)
                || self.stable_index_field_type(source) == Some(container_ty))
    }

    /// `xs.map { … }`、`make()` 这类声明函数调用。
    pub(super) fn is_function_call(&self, source: ExpressionId) -> bool {
        self.inputs
            .typed
            .call(self.id(self.ungrouped(source)))
            .is_some_and(|call| matches!(call.target(), UnitCallTarget::Declaration(_)))
    }
}
