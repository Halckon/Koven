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

    pub(in crate::ssa::unit_plan) fn freeze_direct_field(
        &mut self,
        request: &super::super::direct_owned_field::WorklistRequest,
        owner: SourceToken,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        span: Span,
    ) -> Result<UnitExpressionId, LoweringError> {
        let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
        if self.plan.direct_field.is_some()
            || !self
                .plan
                .source(owner)
                .is_some_and(|key| request.is_caller(key))
        {
            return Err(missing());
        }
        let source = request.source();
        let callable = self.nominate_direct_field_probe(owner, source.formation, pending, span)?;
        self.plan.direct_field = Some(request.freeze(owner, callable));
        Ok(source.formation)
    }

    pub(in crate::ssa::unit_plan) fn into_direct_field_partial_plan(self) -> UnitCallablePlan {
        self.plan
    }
}

impl UnitCallablePlan {
    pub(in crate::ssa) fn direct_owned_field_probe(
        &self,
    ) -> Option<&super::super::direct_owned_field::PlannedField> {
        self.direct_field.as_ref()
    }
}
