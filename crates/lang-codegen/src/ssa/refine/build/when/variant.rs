//! 枚举变体标签分支：统一处理值、已快照标签、可空标签和借用标签的 `when` 跳转。
use super::*;

impl Builder<'_, '_> {
    pub(super) fn branch_enum_variant(
        &mut self,
        subject: WhenSubject,
        variant: usize,
        negated: bool,
        edges: (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        let matches = match subject {
            WhenSubject::Value(owner) => self.variant_test(owner, variant, negated, span)?,
            WhenSubject::Tag(tag) | WhenSubject::NullableTag(tag) => {
                self.variant_tag_test(tag, variant, negated, span)?
            }
            WhenSubject::BorrowedTag { loan, .. } => {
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
                self.variant_tag_test(tag, variant, negated, span)?
            }
            WhenSubject::Nullable { .. }
            | WhenSubject::CopyableNullable { .. }
            | WhenSubject::Field(_) => {
                return Err(error(LoweringErrorKind::UnsupportedNode, span));
            }
        };
        self.terminate(
            RTerm::Branch {
                condition: matches,
                when_true: edges.0,
                when_false: edges.1,
            },
            span,
        )
    }
}
