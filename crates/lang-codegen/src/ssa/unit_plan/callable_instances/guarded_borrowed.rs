//! A selected callback gets the original concrete arms, never a joined owner.
use super::*;

impl CallablePlanner<'_> {
    pub(super) fn guarded_borrowed_arms(
        &self,
        call: UnitExpressionId,
        expression: UnitExpressionId,
        parameter_slot: usize,
        span: Span,
    ) -> Result<Option<[(UnitExpressionId, UnitSymbolId); 2]>, LoweringError> {
        let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
        if let Some(proof) = self.owned.retained_alias_view(call) {
            let view = proof.view_end();
            if proof.points().1 != call
                || view.call() != call
                || view.argument() != expression
                || proof.callback_slot() != parameter_slot
            {
                return Err(missing());
            }
            return Ok(Some(proof.arms()));
        }
        let arms = self
            .owned
            .callback_cleanup(call)
            .and_then(|proof| (proof.points().2 == expression).then(|| proof.arms()))
            .or_else(|| {
                let proof = self.owned.conditional_alias_view(call)?;
                let view = proof.view_end()?;
                (view.call() == call && view.argument() == expression).then(|| proof.arms())
            });
        if arms.is_some() && parameter_slot != 0 {
            return Err(missing());
        }
        Ok(arms)
    }
}
