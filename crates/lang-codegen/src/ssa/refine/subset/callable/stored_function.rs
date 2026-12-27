//! `Result` 函数载荷的准入（SPEC-1383）：构造、`?`、整体移出，以及就地借出后调用。
use super::*;
use crate::ssa::model::SsaTypeId;

impl Checker<'_, '_> {
    /// `payload` 是内建 `Result` 类型 `root` 的函数载荷，且已有唯一具体布局。
    pub(in crate::ssa::refine::subset) fn stored_function_payload(
        &self,
        root: UnitTypeId,
        payload: UnitTypeId,
    ) -> bool {
        self.inputs.stored_callables.contains_key(&payload)
            && matches!(self.kind(root), Some(UnitTypeKind::Nominal { declaration, .. })
                if Some(*declaration) == self.inputs.names.builtin_result_declaration())
    }

    /// 存入载荷的函数值；实参的实际布局必须正是载荷布局，不做转换。
    pub(in crate::ssa::refine::subset) fn stored_function_argument(
        &mut self,
        value: ExpressionId,
        payload: UnitTypeId,
    ) -> bool {
        self.expression_type(value) == Some(payload)
            && self
                .callable_ssa_type(value)
                .is_some_and(|layout| self.inputs.stored_callables.get(&payload) == Some(&layout))
            && self.callable_value_expr(value)
    }

    /// 从 `Result` 取出的函数值（`?` 或已收窄的载荷字段）沿用载荷布局。
    pub(in crate::ssa::refine::subset) fn stored_function_read(
        &self,
        expression: ExpressionId,
    ) -> Option<SsaTypeId> {
        let id = self.id(self.ungrouped(expression));
        let typed = self.inputs.typed;
        let root = if let Some(propagation) = typed.result_propagation(id) {
            propagation.operand_carrier()
        } else {
            let UnitAggregateProjectionReceiver::Expression(receiver) =
                typed.aggregate_projection(id)?.receiver()
            else {
                return None;
            };
            let UnitTypeKind::EnumCase { root, .. } =
                self.kind(typed.expression_type(receiver)?)?
            else {
                return None;
            };
            *root
        };
        let payload = self.expression_type(expression)?;
        self.stored_function_payload(self.c(root), payload)
            .then(|| self.inputs.stored_callables.get(&payload).copied())
            .flatten()
    }

    /// 载荷留在原 owner 中，只在本次调用期间共享借出：`m.success()`、`apply(m.success)`。
    pub(in crate::ssa::refine::subset) fn lent_stored_function(
        &mut self,
        expression: ExpressionId,
    ) -> bool {
        let id = self.id(self.ungrouped(expression));
        let Some(projection) = self.inputs.typed.aggregate_projection(id) else {
            return false;
        };
        if self.stored_function_read(expression).is_none() {
            return false;
        }
        let lent = if let Some(field) = self.inputs.borrowed_case_field(id) {
            self.borrowed_cases.contains(&field.case)
        } else {
            self.inputs.owned_case_payload(projection)
                && self.borrowed_enum_payload(projection) == Some(true)
        };
        self.migrated |= lent;
        lent
    }
}
