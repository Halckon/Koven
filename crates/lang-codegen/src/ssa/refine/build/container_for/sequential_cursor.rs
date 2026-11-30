//! Shared cursor step for a checked sequential provider frame.
use super::{BinaryOperator, Builder, EntityType, LoweringError, ROp, SeqForFrame, Span};

impl Builder<'_, '_> {
    pub(super) fn advance_sequential_cursor(
        &mut self,
        seq: SeqForFrame,
        span: Span,
    ) -> Result<(), LoweringError> {
        let next = self.value(
            ROp::Binary {
                operator: BinaryOperator::Add,
                left: seq.cursor,
                right: seq.step,
            },
            EntityType::Value(seq.int_ty),
            span,
        )?;
        self.push(ROp::Alias { source: next }, vec![seq.cursor], span)
    }
}
