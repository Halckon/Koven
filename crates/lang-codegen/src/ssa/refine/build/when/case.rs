//! enum 主体与无载荷 case 的比较：值条件和 `is` 条件共用 tag 比较。
use lang_frontend::{
    ast::ExpressionId,
    source::Span,
    type_checking::{BuiltinType, UnitConstructionTarget, UnitTypeId},
};

use super::*;

impl Builder<'_, '_> {
    /// 主体与无载荷 case 判等；与 `is` 相同，只比较 tag。
    pub(super) fn subject_case_value_test(
        &mut self,
        subject: WhenSubject,
        root: UnitTypeId,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        match subject {
            WhenSubject::Value(owner) => self.case_value_test(owner, root, expression, span),
            WhenSubject::Tag(tag) => {
                let variant = self.case_value_variant(root, expression, span)?;
                self.variant_tag_test(tag, variant, false, span)
            }
            WhenSubject::BorrowedTag { loan, .. } => {
                let variant = self.case_value_variant(root, expression, span)?;
                self.borrowed_variant_test(loan, variant, false, span)
            }
            WhenSubject::Nullable { .. }
            | WhenSubject::CopyableNullable { .. }
            | WhenSubject::Field(_) => Err(error(LoweringErrorKind::UnsupportedNode, span)),
        }
    }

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
    fn case_value_variant(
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

    /// 对借用的 enum 读取 tag 并与 `variant` 比较。verifier 要求比较位于所选边的前驱块，
    /// 因此每个条件各读一次，不复用更早条件的 tag。
    pub(super) fn borrowed_variant_test(
        &mut self,
        loan: Slot,
        variant: usize,
        negated: bool,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let integer = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::Int)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let tag = self.value(
            ROp::TaggedDiscriminant { owner: loan },
            EntityType::Value(self.ssa_type(integer, span)?),
            span,
        )?;
        self.variant_tag_test(tag, variant, negated, span)
    }
}
