//! enum 主体与无载荷 case 的比较：值条件和 `is` 条件共用 tag 比较。
use lang_frontend::{
    ast::ExpressionId,
    source::Span,
    type_checking::{UnitConstructionTarget, UnitTypeId},
};

use super::*;

impl Builder<'_, '_> {
    /// A payloadless case value compared with the subject: only its identity is used.
    /// The test is anchored at the `when` entry, like a type test.
    pub(super) fn case_value_test(
        &mut self,
        owner: Slot,
        root: UnitTypeId,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let variant = self.case_value_variant(root, expression, span)?;
        self.variant_test(owner, variant, false, span)
    }

    /// 无载荷 case 值条件对应的变体；与它判等就是比较 tag，不构造也不读取载荷。
    pub(super) fn case_value_variant(
        &self,
        root: UnitTypeId,
        expression: ExpressionId,
        span: Span,
    ) -> Result<usize, LoweringError> {
        let id = self.unit(self.ungrouped_expr(expression)?);
        let descriptor = self
            .inputs
            .typed
            .construction(id)
            .filter(|descriptor| {
                descriptor.expression() == id
                    && descriptor.arguments().is_empty()
                    && self.c(descriptor.result_type()) == root
            })
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let UnitConstructionTarget::EnumCase(case) = descriptor.target() else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let (_, variant, _) = self.variant(root, case, span)?;
        Ok(variant)
    }
}
