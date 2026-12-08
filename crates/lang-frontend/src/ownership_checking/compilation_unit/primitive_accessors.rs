//! Lookups for checked atomic root and field replacement facts.
use super::*;

impl CompilationUnitOwnership {
    /// 已检查的 source-qualified 一级字段原子置换。
    #[must_use]
    pub fn field_replacements(&self) -> &[super::super::UnitFieldReplaceOwnershipPlan] {
        &self.field_replacements
    }
    /// 按调用 identity 查询独立字段提交能力。
    #[must_use]
    pub fn field_replacement(
        &self,
        expression: UnitExpressionId,
    ) -> Option<&super::super::UnitFieldReplaceOwnershipPlan> {
        self.field_replacements
            .iter()
            .find(|plan| plan.descriptor().expression() == expression)
    }

    /// 正常执行前缀后已获准的 source-qualified root 原子 commit。
    #[must_use]
    pub fn ownership_primitives(&self) -> &[super::super::UnitOwnershipPrimitiveOwnershipPlan] {
        &self.ownership_primitives
    }
    /// 按调用 identity 查询正常 root commit。
    #[must_use]
    pub fn ownership_primitive(
        &self,
        expression: UnitExpressionId,
    ) -> Option<&super::super::UnitOwnershipPrimitiveOwnershipPlan> {
        self.ownership_primitives
            .iter()
            .find(|plan| plan.descriptor().expression() == expression)
    }
}
