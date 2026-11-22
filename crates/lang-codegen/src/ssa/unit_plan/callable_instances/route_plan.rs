//! Frozen callable route storage, independent of ownership queries.
use super::*;

impl UnitCallablePlan {
    pub(super) fn reserve_source(
        &mut self,
        key: &UnitFunctionInstanceKey,
        span: Span,
    ) -> Result<SourceToken, LoweringError> {
        self.arena
            .intern_source(key.clone())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))
    }

    // Actual arena reservation and route publication after the caller's
    // checked argument and dispatch decision. No ownership provider needed.
    pub(super) fn record_checked_route(
        &mut self,
        caller: SourceToken,
        expression: UnitExpressionId,
        resolved: &ResolvedUnitCallInstance,
        dispatches: bool,
        span: Span,
    ) -> Result<(), LoweringError> {
        if dispatches {
            self.reserve_source(resolved.key(), span)?;
        }
        let route = PlannedUnitCallSite {
            key: resolved.key.clone(),
            delegation: resolved.delegation.clone(),
            dispatches,
        };
        if let Some(previous) = self.routes.insert((caller, expression), route.clone())
            && previous != route
        {
            return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
        }
        Ok(())
    }

    pub(in crate::ssa) fn source(&self, token: SourceToken) -> Option<&UnitFunctionInstanceKey> {
        self.arena.source(token)
    }

    pub(in crate::ssa) fn callable(
        &self,
        token: CallableToken,
    ) -> Option<&CallableKey<UnitExpressionId>> {
        self.arena.callable(token)
    }

    pub(in crate::ssa) fn call_site(
        &self,
        caller: SourceToken,
        expression: UnitExpressionId,
    ) -> Option<&PlannedUnitCallSite> {
        self.routes.get(&(caller, expression))
    }

    pub(in crate::ssa) fn runtime_callback(
        &self,
        source: SourceToken,
        constructor: UnitExpressionId,
    ) -> Option<CallableToken> {
        self.runtime_callbacks.get(&(source, constructor)).copied()
    }

    #[cfg(test)]
    pub(in crate::ssa) fn borrowed_argument(
        &self,
        source: SourceToken,
        argument: UnitExpressionId,
    ) -> Option<CallableToken> {
        self.borrowed_arguments.get(&(source, argument)).copied()
    }

    /// Every concrete callable a source passes to a Borrow function parameter.
    pub(in crate::ssa) fn borrowed_arguments(
        &self,
        source: SourceToken,
    ) -> impl Iterator<Item = CallableToken> + '_ {
        self.borrowed_arguments
            .iter()
            .filter(move |((caller, _), _)| *caller == source)
            .map(|(_, token)| *token)
    }

    pub(in crate::ssa) fn prefix_views(&self) -> impl Iterator<Item = (UnitTypeId, Span)> + '_ {
        self.prefix_views.iter().map(|(&ty, &span)| (ty, span))
    }

    pub(in crate::ssa) fn callable_return(
        &self,
        factory: SourceToken,
    ) -> Option<UnitPlannedCallableReturn> {
        self.returns.get(&factory).copied()
    }
}
