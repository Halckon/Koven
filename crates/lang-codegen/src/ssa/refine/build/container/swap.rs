//! `Array<T>.swap(i, j)` / `MutableList<T>.swap(i, j)` lowering in the refined CFG.

use lang_frontend::{ast::ExpressionId, ownership_checking::UnitDropPoint, source::Span};

use super::super::{Builder, IndexReceiver, Lowered};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    refine::body::ROp,
};

impl Builder<'_, '_> {
    pub(super) fn container_swap(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .container_swap(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let symbol = self.named_container_symbol(descriptor.receiver().expression(), span)?;
        let Some(first_index) = self.lower_index_with_receiver(
            descriptor.first_index().expression(),
            &[],
            IndexReceiver::Other,
        )?
        else {
            return Ok(Lowered::Diverged);
        };
        let Some(second_index) = self.lower_index_with_receiver(
            descriptor.second_index().expression(),
            &[],
            IndexReceiver::Other,
        )?
        else {
            return Ok(Lowered::Diverged);
        };
        let owner = if let Some(loan) = self.inout_loan(symbol) {
            self.end_views_of(symbol, span)?;
            loan
        } else {
            *self
                .bindings
                .get(&symbol)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
        };
        self.push(
            ROp::ContainerSwap {
                owner,
                first_index,
                second_index,
            },
            Vec::new(),
            span,
        )?;
        self.drops(UnitDropPoint::AfterExpression(descriptor.first_index()))?;
        self.drops(UnitDropPoint::AfterExpression(descriptor.second_index()))?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Unit)
    }
}
