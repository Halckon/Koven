//! `when` 条件 `in c` / `!in c` 的准入：Map（SPEC-0857）与顺序容器（SPEC-0981）。
use super::super::Checker;
use lang_frontend::{
    ast::ExpressionId,
    parser::WhenCondition,
    type_checking::{
        Copyability, ExpressionCategory, ParameterMode, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

impl Checker<'_, '_> {
    /// `None` 表示该条件不是登记过的成员判定，交回区间条件准入。
    pub(super) fn when_membership(
        &mut self,
        site: (UnitExpressionId, usize, usize),
        subject: ExpressionId,
        subject_type: UnitTypeId,
        condition: &WhenCondition,
    ) -> Option<bool> {
        if !self.inputs.is_when_membership(site.0, site.1, site.2) {
            return None;
        }
        let WhenCondition::Contains { expression, .. } = condition else {
            return Some(false);
        };
        if let Some(fact) = self.inputs.map_when_selector(site, subject, condition) {
            let map = self.c(fact.map_type());
            let key = self.c(fact.key_type());
            return Some(
                self.map_kv(map).is_some_and(|(map_key, _)| map_key == key)
                    && (self.named_container_owner(*expression, map, true).is_some()
                        || self.narrowed_container(*expression, map)
                        || (self.inputs.is_field_projection(*expression)
                            && !self.inputs.is_case_payload(*expression)
                            && self.shared_field_read_type(*expression, None) == Some(map))
                        || self.expression(*expression)),
            );
        }
        let Some(fact) = self
            .inputs
            .sequential_when_selector(site, subject, condition)
        else {
            return Some(false);
        };
        let element = self.c(fact.element_type());
        // 主体只在外层可空性上与元素类型不同；其余形状没有对应的适配。
        let subject_ok = subject_type == element
            || self.kind(element) == Some(&UnitTypeKind::Nullable(subject_type));
        Some(subject_ok && self.when_container(*expression, self.c(fact.container_type()), element))
    }

    /// 右侧容器在判定期间就地借用；临时容器由本条件的完成点析构。
    fn when_container(
        &mut self,
        receiver: ExpressionId,
        container: UnitTypeId,
        element: UnitTypeId,
    ) -> bool {
        if self.range_view_element(container) == Some(element) {
            // 就地产生的视图（`c.drop(1)`）由所有权阶段以 L0164 拒绝，只有具名视图到达这里。
            return self
                .named_container_owner(receiver, container, true)
                .is_some();
        }
        if self.container_element(container) != Some(element) {
            return false;
        }
        if self.inputs.is_field_projection(receiver) {
            return self.stable_index_field_type(receiver) == Some(container);
        }
        if self
            .named_container_binding(receiver, container)
            .is_some_and(|symbol| {
                matches!(
                    self.parameter_mode(symbol),
                    None | Some(
                        ParameterMode::Value | ParameterMode::Borrow | ParameterMode::Inout
                    )
                )
            })
            || self.narrowed_container(receiver, container)
        {
            return true;
        }
        self.inputs.typed.expression_category(self.id(receiver))
            == Some(ExpressionCategory::Temporary)
            && self.copyability_of(container) == Copyability::MoveOnly
            && self.expression(receiver)
    }
}
