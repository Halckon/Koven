//! SPEC-1393：准入只读取标记的字段判定；来源不受支持时返回 `false`，由入口报不支持。
use lang_frontend::{
    ast::ExpressionId,
    parser::WhenCondition,
    type_checking::{Copyability, UnitTypeId},
};

use crate::ssa::refine::subset::Checker;
use crate::ssa::{lowering_support::is_null_literal, refine::tested_field::TestedField};

impl Checker<'_, '_> {
    /// MoveOnly 字段或容器元素可以在判定期间就地借用。
    pub(in crate::ssa::refine::subset) fn tested_field_read(
        &mut self,
        operand: ExpressionId,
        ty: UnitTypeId,
    ) -> bool {
        // Copyable 字段按值读出，父对象由普通读取路径处理。
        if self.copyability_of(ty) == Copyability::Copyable {
            self.note_nullable(ty);
            self.migrated = true;
            return self.expression(operand);
        }
        if let Some(element) = self.inputs.move_only_element(operand) {
            let ok = self.element_operand_place(&element, None);
            if ok {
                self.note_nullable(ty);
                self.migrated = true;
            }
            return ok;
        }
        if let Some(access) = self.inputs.box_value_access(operand) {
            let ok = access.payload == ty
                && self.box_payload(access.box_type) == Some(access.payload)
                && self.box_owner(&access);
            if ok {
                self.note_nullable(ty);
                self.migrated = true;
            }
            return ok;
        }
        if let Some((root, payload)) = self.inputs.rc_value_access(operand) {
            let ok = payload == ty
                && self.storage_type(ty)
                && self.rc_operation_on_owner(root).is_some();
            if ok {
                self.note_nullable(ty);
                self.migrated = true;
            }
            return ok;
        }
        let parent = self.inputs.field_chain_temporary(operand);
        let ok = self.shared_field_read_type(operand, parent) == Some(ty);
        if ok {
            // 提前退出时，建造器先归还字段借用再析构临时父对象。
            self.temporary_field_parents.extend(parent);
            self.note_nullable(ty);
            self.migrated = true;
        }
        ok
    }

    /// 字段主体的条件支持 `null`、`is` / `!is` 与无载荷 enum case 值比较，都不求值新的操作数。
    pub(in crate::ssa::refine::subset) fn tested_field_condition(
        &self,
        field: TestedField,
        condition: &WhenCondition,
    ) -> bool {
        match condition {
            WhenCondition::Expression(value) => {
                field.nullable && is_null_literal(self.inputs.parsed, *value)
                    || field
                        .root
                        .is_some_and(|root| self.case_value_condition(*value, root))
            }
            WhenCondition::TypeTest { type_ref, .. } => field
                .root
                .is_some_and(|root| self.type_test_target(*type_ref, root)),
            WhenCondition::Contains { .. } => false,
        }
    }
}
