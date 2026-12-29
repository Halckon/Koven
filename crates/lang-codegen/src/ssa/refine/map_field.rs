//! SPEC-1392：class 字段作 Map 操作的接收者或查询键。
use lang_frontend::{
    ast::ExpressionId,
    type_checking::{UnitAggregateProjectionReceiver, UnitExpressionId, UnitTypeKind},
};

use super::RefineInputs;

impl RefineInputs<'_> {
    /// 从具名所有者或 `this` 出发的字段链，求值没有副作用，借用可以推迟到使用时取得。
    /// 枚举载荷、容器元素的字段与临时父对象仍走各自原有的规则。
    pub(super) fn stable_field_place(&self, expression: ExpressionId) -> bool {
        self.is_field_projection(expression)
            && !self.is_case_payload(expression)
            && self.element_field_path(expression).is_none()
            && self.field_chain_temporary(expression).is_none()
    }

    /// `r.success` 一类已收窄 case 的载荷。
    pub(super) fn is_case_payload(&self, receiver: ExpressionId) -> bool {
        let Ok(root) = crate::ssa::borrow_result_support::ungroup(self.parsed, receiver, self.span)
        else {
            return false;
        };
        let Some(UnitAggregateProjectionReceiver::Expression(owner)) = self
            .typed
            .aggregate_projection(UnitExpressionId::new(self.source_unit, root))
            .map(|projection| projection.receiver())
        else {
            return false;
        };
        self.typed.expression_type(owner).is_some_and(|ty| {
            matches!(
                self.typed.types().get(ty),
                Some(UnitTypeKind::EnumCase { .. })
            )
        })
    }
}
