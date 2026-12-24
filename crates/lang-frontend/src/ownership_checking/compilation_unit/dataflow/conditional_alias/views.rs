//! Real normal dispatch/end observations for the original callback view and the retained scalar.
use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct FirstWitness {
    pub(in crate::ownership_checking::compilation_unit) view: UnitLoanFact,
    pub(in crate::ownership_checking::compilation_unit) scalar: UnitLoanFact,
}

#[derive(Default)]
pub(super) struct FirstObservation {
    view: Option<UnitLoanFact>,
    scalar: Option<UnitLoanFact>,
    view_ended: bool,
    scalar_ended: bool,
    returned: bool,
    printed: bool,
}
impl FirstObservation {
    pub(super) fn seal(self, site: &Site) -> Option<Option<FirstWitness>> {
        if site.first_steps() == 0 {
            return Some(None);
        }
        if !self.view_ended || !self.scalar_ended || !self.returned || !self.printed {
            return None;
        }
        Some(Some(FirstWitness {
            view: self.view?,
            scalar: self.scalar?,
        }))
    }
}
impl Site {
    pub(super) fn first_steps(&self) -> usize {
        2 * usize::from(
            self.retained
                .as_ref()
                .is_some_and(|site| site.first.is_some()),
        )
    }
}
impl Scope {
    fn first_call(&self, call: UnitExpressionId) -> bool {
        self.site
            .retained
            .as_ref()
            .and_then(|retained| retained.first.as_ref())
            .is_some_and(|first| first.call == call)
    }
    fn has_selected_pair(&self, state: &State) -> bool {
        self.binding_is_pair(state, self.site.chosen)
            && self.live_pair(state).is_some()
            && self
                .site
                .arms
                .iter()
                .all(|arm| !state.moved.contains_key(&arm.source))
    }
    pub(super) fn observe_first_statement(
        &mut self,
        statement: StatementId,
        flows: &Flows,
    ) -> bool {
        let Some(first) = self
            .site
            .retained
            .as_ref()
            .and_then(|retained| retained.first.as_ref())
        else {
            return false;
        };
        let index = if statement == first.statement {
            2
        } else if statement == first.following_print.0 {
            3
        } else {
            return false;
        };
        self.invalid |= self.observed_statements != index
            || flows.breaks.is_some()
            || flows.continues.is_some()
            || !flows
                .next
                .as_ref()
                .is_some_and(|s| self.has_selected_pair(s))
            || !self.first.returned
            || (index == 3 && !self.first.printed);
        self.observed_statements += 1;
        true
    }
    pub(super) fn observe_first_return(&mut self, call: UnitExpressionId, flows: &Flows) {
        let Some(first) = self
            .site
            .retained
            .as_ref()
            .and_then(|retained| retained.first.as_ref())
        else {
            return;
        };
        let returned = if call == first.call {
            &mut self.first.returned
        } else if call == first.following_print.1 {
            &mut self.first.printed
        } else {
            return;
        };
        // The same captured pair must still be live after each actual normal call.
        let expected_index = if call == first.call { 2 } else { 3 };
        let was_returned = *returned;
        self.invalid |= was_returned || self.observed_statements != expected_index;
        *returned = true;
        self.invalid |= !self.first.view_ended
            || !self.first.scalar_ended
            || !flows.next.as_ref().is_some_and(|s| {
                !s.pending_closure_calls.contains_key(&call) && self.has_selected_pair(s)
            });
    }
}

impl Checker<'_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn observe_alias_view_fact(
        &mut self,
        loan: &UnitLoanFact,
    ) {
        let Some(scope) = self.conditional_alias.current.as_mut() else {
            return;
        };
        if let Some(first) = scope
            .site
            .retained
            .as_ref()
            .and_then(|retained| retained.first.as_ref())
            .filter(|first| first.call == loan.call())
        {
            let (target, slot) = if loan.argument() == first.scalar.0 {
                (first.scalar.1, &mut scope.first.scalar)
            } else if loan.argument() == first.callback {
                (scope.site.chosen, &mut scope.first.view)
            } else {
                return;
            };
            scope.invalid |= loan.kind() != LoanKind::Shared
                || !matches!(loan.target(),UnitLoanTarget::Place(place) if place.is_root() && place.root()==target)
                || slot.replace(loan.clone()).is_some();
            return;
        }
        if scope.site.call == loan.call()
            && let Some(retained) = &scope.site.retained
            && retained.scalar.0 == loan.argument()
        {
            if loan.kind() != LoanKind::Shared
                || !match (retained.scalar.1, loan.target()) {
                    (Some(root), UnitLoanTarget::Place(place)) => {
                        place.is_root() && place.root() == root
                    }
                    (None, UnitLoanTarget::Temporary(argument)) => {
                        *argument == retained.scalar.0 && retained.first.is_some()
                    }
                    _ => false,
                }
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
        let first = scope.first_call(call);
        let fact = if first {
            scope.first.view.as_ref()?
        } else {
            scope.view.as_ref()?
        };
        if (!first && scope.site.call != call)
            || scope.invalid
            || scope.observed_statements
                != 1 + usize::from(scope.site.alias.is_some())
                    + usize::from(scope.site.retained.is_some())
                    + if first { 0 } else { scope.site.first_steps() }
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
        let Some(scope) = self.conditional_alias.current.as_mut().filter(|scope| {
            (scope.site.call == call && scope.site.view_operand.is_some()) || scope.first_call(call)
        }) else {
            return;
        };
        if scope.first_call(call) {
            scope.invalid |= scope.first.view_ended;
            scope.first.view_ended = before.is_some_and(|actual| !state.loans.contains(&actual));
            return;
        }
        scope.invalid |= scope.view_ended;
        scope.view_ended = before.is_some_and(|actual| !state.loans.contains(&actual));
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn retained_scalar_at_dispatch(
        &self,
        call: UnitExpressionId,
        state: &State,
    ) -> Option<ActiveLoan> {
        let scope = self.conditional_alias.current.as_ref()?;
        let first = scope.first_call(call);
        let scalar = if first {
            scope.first.scalar.as_ref()?
        } else {
            scope.scalar.as_ref()?
        };
        if scope.invalid
            || scope.site.retained.is_none()
            || (!first && scope.site.call != call)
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
        let Some(scope) = self.conditional_alias.current.as_mut().filter(|scope| {
            (scope.site.call == call && scope.site.retained.is_some()) || scope.first_call(call)
        }) else {
            return;
        };
        if scope.first_call(call) {
            scope.invalid |= scope.first.scalar_ended;
            scope.first.scalar_ended = before.is_some_and(|loan| !state.loans.contains(&loan));
            return;
        }
        scope.invalid |= scope.scalar_ended;
        scope.scalar_ended = if scope
            .site
            .retained
            .as_ref()
            .is_some_and(|retained| retained.first.is_some() && retained.scalar.1.is_none())
        {
            // Copyable literal has an actual typed LoanFact, not an ActiveLoan.
            // The independent planner must observe this exact pending token at normal return.
            before.is_none() && scope.view_ended && scope.scalar.as_ref().is_some_and(|loan|matches!(loan.target(),UnitLoanTarget::Temporary(argument) if *argument==loan.argument()))
        } else {
            before.is_some_and(|loan| !state.loans.contains(&loan))
        };
    }
}
