//! Dormant diagnostic bridge to the real callable arena. Never a complete worklist.
use super::*;

impl CallablePlanner<'_> {
    pub(in crate::ssa::unit_plan) fn nominate_direct_field_probe(
        &mut self,
        caller: SourceToken,
        formation: UnitExpressionId,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        span: Span,
    ) -> Result<CallableToken, LoweringError> {
        let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
        let token = self
            .origin(caller, &BTreeMap::new(), formation, pending, span)?
            .ok_or_else(missing)?;
        if self.plan.callable(token)
            != Some(&CallableKey::Lambda {
                owner: caller,
                expression: formation,
            })
        {
            return Err(missing());
        }
        Ok(token)
    }

    pub(in crate::ssa::unit_plan) fn into_direct_field_partial_plan(self) -> UnitCallablePlan {
        self.plan
    }
}
