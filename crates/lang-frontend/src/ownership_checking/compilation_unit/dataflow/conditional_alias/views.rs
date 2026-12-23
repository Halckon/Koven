//! Real normal dispatch/end observations for the original callback view and the retained scalar.
use super::*;

impl Checker<'_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn observe_alias_view_fact(
        &mut self,
        loan: &UnitLoanFact,
    ) {
        let Some(scope) = self.conditional_alias.current.as_mut() else {
            return;
        };
        if scope.site.call == loan.call()
            && let Some(retained) = &scope.site.retained
            && retained.scalar.0 == loan.argument()
        {
            if loan.kind() != LoanKind::Shared
                || !matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root()==retained.scalar.1)
            {
                scope.invalid = true;
            } else {
                scope.invalid |= scope.scalar.replace(loan.clone()).is_some();
            }
        }
        if scope.site.call == loan.call() && scope.site.view_operand == Some(loan.argument()) {
            if loan.kind() != LoanKind::Shared
                || !matches!(loan.target(), UnitLoanTarget::Place(place)
                    if place.is_root() && place.root() == scope.site.chosen)
            {
                scope.invalid = true;
            } else {
                scope.invalid |= scope.view.replace(loan.clone()).is_some();
            }
        }
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn alias_view_at_dispatch(
        &self,
        call: UnitExpressionId,
        state: &State,
    ) -> Option<ActiveLoan> {
        let scope = self.conditional_alias.current.as_ref()?;
        let fact = scope.view.as_ref()?;
        if scope.site.call != call
            || scope.invalid
            || scope.observed_statements
                != 1 + usize::from(scope.site.alias.is_some())
                    + usize::from(scope.site.retained.is_some())
            || !scope.binding_is_pair(state, scope.site.chosen)
            || scope.live_pair(state).is_none()
        {
            return None;
        }
        let mut exact = state.loans.iter().filter(|loan| loan.owner == ActiveLoanOwner::Call(call)
            && !loan.reserved && loan.kind == LoanKind::Shared && loan.origin == fact.begin_span()
            && matches!((&loan.target, fact.target()), (ActiveLoanTarget::Place(place), UnitLoanTarget::Place(actual)) if place == actual));
        let active = exact.next()?;
        exact.next().is_none().then(|| active.clone())
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn close_alias_view(
        &mut self,
        call: UnitExpressionId,
        before: Option<ActiveLoan>,
        state: &State,
    ) {
        let Some(scope) = self
            .conditional_alias
            .current
            .as_mut()
            .filter(|scope| scope.site.call == call && scope.site.view_operand.is_some())
        else {
            return;
        };
        scope.invalid |= scope.view_ended;
        scope.view_ended = before.is_some_and(|actual| !state.loans.contains(&actual));
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn retained_scalar_at_dispatch(
        &self,
        call: UnitExpressionId,
        state: &State,
    ) -> Option<ActiveLoan> {
        let scope = self.conditional_alias.current.as_ref()?;
        let scalar = scope.scalar.as_ref()?;
        if scope.invalid
            || scope.site.retained.is_none()
            || scope.site.call != call
            || self.alias_view_at_dispatch(call, state).is_none()
        {
            return None;
        }
        let mut exact=state.loans.iter().filter(|loan| loan.owner==ActiveLoanOwner::Call(call) && !loan.reserved && loan.kind==LoanKind::Shared && loan.origin==scalar.begin_span()
            && matches!((&loan.target,scalar.target()),(ActiveLoanTarget::Place(place),UnitLoanTarget::Place(actual)) if place==actual));
        let active = exact.next()?;
        exact.next().is_none().then(|| active.clone())
    }
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn close_retained_scalar(
        &mut self,
        call: UnitExpressionId,
        before: Option<ActiveLoan>,
        state: &State,
    ) {
        let Some(scope) = self
            .conditional_alias
            .current
            .as_mut()
            .filter(|scope| scope.site.call == call && scope.site.retained.is_some())
        else {
            return;
        };
        scope.invalid |= scope.scalar_ended;
        scope.scalar_ended = before.is_some_and(|loan| !state.loans.contains(&loan));
    }
}
