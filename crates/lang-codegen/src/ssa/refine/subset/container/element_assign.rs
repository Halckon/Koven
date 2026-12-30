//! Element assignment (`xs[i] = v`) and compound assignment (`xs[i] += v`) subset rules
//! for owned mutable containers, `inout` parameter formals, and mutable field receivers.
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    type_checking::{BuiltinType, Copyability, UnitTypeKind},
};

use super::super::Checker;

impl Checker<'_, '_> {
    /// Whether the assignment target is a container element (`xs[i] = v`).
    pub(in crate::ssa::refine::subset) fn is_element_target(&self, target: ExpressionId) -> bool {
        let root = self.ungrouped(target);
        self.inputs.typed.element_place(self.id(root)).is_some()
    }

    /// `xs[i] = v` on an owned mutable container, a supported `inout` formal, or a mutable field.
    pub(in crate::ssa::refine::subset) fn element_assignment(
        &mut self,
        assignment: ExpressionId,
        target: ExpressionId,
        value: ExpressionId,
    ) -> bool {
        let Ok(_) = self.inputs.parsed.ast().expressions().get(assignment) else {
            return false;
        };
        let assignment_id = self.id(assignment);
        let root_target = self.ungrouped(target);
        let target_id = self.id(root_target);
        let Some(place_desc) = self.inputs.typed.element_place(target_id) else {
            return false;
        };
        let Some(container_ty) = self.expression_type_of(place_desc.receiver()) else {
            return false;
        };
        let element_ty = self.c(place_desc.element_type());
        let inout_array = !self.unit(element_ty)
            && self
                .inputs
                .inout_mutable_element_formal(target_id)
                .is_some_and(|owner| self.known.contains(&owner));
        // 字段与元素之内的替换按元素存储槽降级，`Unit` 没有存储槽。
        let receiver = place_desc.receiver().expression();
        let field_container = !self.unit(element_ty)
            && (self.mutable_field_projection(receiver, container_ty)
                || self.mutable_element_container(receiver, container_ty));
        if !place_desc.is_mutable()
            || place_desc.receiver().source_unit() != self.inputs.source_unit
            || place_desc.index().source_unit() != self.inputs.source_unit
            || self.container_element(container_ty) != Some(element_ty)
            || (!inout_array
                && !field_container
                && self
                    .named_container_owner(place_desc.receiver().expression(), container_ty, false)
                    .is_none()
                && !self.narrowed_owned_container(place_desc.receiver().expression(), container_ty))
        {
            return false;
        }
        let facts: Vec<_> = self
            .inputs
            .owned
            .drops()
            .iter()
            .filter(|fact| fact.point() == UnitDropPoint::AfterReplacement(assignment_id))
            .collect();
        let drop_ok = if self.copyability_of(element_ty) == Copyability::MoveOnly {
            matches!(
                facts.as_slice(),
                [fact] if fact.target() == UnitDropTarget::ReplacedElement(assignment_id)
            )
        } else {
            // 泛型实例沿用模板的事实：`T` 按 MoveOnly 登记，具体类型可复制时析构为空操作。
            facts.is_empty()
                || !self.inputs.substitutions.is_empty()
                    && matches!(facts.as_slice(), [fact]
                        if fact.target() == UnitDropTarget::ReplacedElement(assignment_id))
        };
        let index = place_desc.index().expression();
        if !drop_ok || !self.is_int_index(index) || !self.expression(index) {
            return false;
        }
        // The ordinary builder evaluates the index first and exits before
        // demanding an RHS value. The unreachable RHS may have no call facts.
        let exits_before_replacement = inout_array
            && self.inputs.typed.expression_falls_through(self.id(index)) == Some(false);
        if !exits_before_replacement {
            let replacement_supported = self.adaptable_element(value, element_ty)
                || (inout_array
                    && self.expression_type(value).is_some_and(|ty| {
                        matches!(
                            self.kind(ty),
                            Some(UnitTypeKind::Builtin(BuiltinType::Nothing))
                        )
                    }));
            if !replacement_supported || !self.delivered(value) {
                return false;
            }
        }
        self.element_replacements.insert(assignment_id);
        self.migrated = true;
        true
    }

    /// `xs[i] += v` on a numeric element of an owned container, `inout` formal, or mutable field.
    pub(in crate::ssa::refine::subset) fn element_compound_assignment(
        &mut self,
        assignment: ExpressionId,
        target: ExpressionId,
        _operator: lang_frontend::parser::AssignmentOperator,
        value: ExpressionId,
    ) -> bool {
        let Ok(_) = self.inputs.parsed.ast().expressions().get(assignment) else {
            return false;
        };
        let assignment_id = self.id(assignment);
        let root_target = self.ungrouped(target);
        let target_id = self.id(root_target);
        let Some(place_desc) = self.inputs.typed.element_place(target_id) else {
            return false;
        };
        let Some(container_ty) = self.expression_type_of(place_desc.receiver()) else {
            return false;
        };
        let element_ty = self.c(place_desc.element_type());
        let inout_array = self
            .inputs
            .inout_mutable_element_formal(target_id)
            .is_some_and(|owner| self.known.contains(&owner));
        let receiver = place_desc.receiver().expression();
        let field_container = self.mutable_field_projection(receiver, container_ty)
            || self.mutable_element_container(receiver, container_ty);
        if !place_desc.is_mutable()
            || place_desc.receiver().source_unit() != self.inputs.source_unit
            || place_desc.index().source_unit() != self.inputs.source_unit
            || !self.numeric_type(element_ty)
            || self.container_element(container_ty) != Some(element_ty)
            || (!inout_array
                && !field_container
                && self
                    .named_container_owner(place_desc.receiver().expression(), container_ty, false)
                    .is_none()
                && !self.narrowed_owned_container(place_desc.receiver().expression(), container_ty))
            || !self.compound_rhs_matches(value, element_ty)
        {
            return false;
        }
        #[cfg(test)]
        super::compound_drop_work::probe();
        let point = UnitDropPoint::AfterReplacement(assignment_id);
        let drops = self.inputs.owned.drops();
        let has_drop = if let Some(index) = self.inputs.drop_index {
            !index.emission_rows(point, drops).is_empty()
        } else {
            drops.iter().any(|fact| {
                #[cfg(test)]
                super::compound_drop_work::visit();
                fact.point() == point
            })
        };
        if has_drop {
            return false;
        }
        let index = place_desc.index().expression();
        if !self.is_int_index(index) || !self.expression(index) || !self.expression(value) {
            return false;
        }
        self.element_replacements.insert(assignment_id);
        self.migrated = true;
        true
    }
}
