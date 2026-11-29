//! Core, single-body no-carry lifecycle. Adapters supply actual checker snapshots.
//! No research observer or ambient session grants permission through this protocol.
use crate::{
    ast::{ExpressionId, ItemId, StatementId},
    source::{SourceId, Span},
};
use std::rc::Rc;

mod counter_break_shape;
mod counter_shape;
pub(crate) mod shape;
#[cfg(test)]
mod tests;

pub(crate) enum Proof<B> {
    Straight(Plan<B>),
    Branch(ExpressionId, [Plan<B>; 2]),
    CounterBranch(ExpressionId, [Plan<B>; 2], CounterPlan<B>),
    CounterBreakBranch(
        ExpressionId,
        [Plan<B>; 2],
        CounterPlan<B>,
        CounterBreakPlan<B>,
    ),
    BreakBranch(ExpressionId, [Plan<B>; 2], BreakPlan),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BreakPlan {
    pub(crate) loop_statement: StatementId,
    pub(crate) loop_body: StatementId,
    pub(crate) break_statement: StatementId,
    pub(crate) break_expression: ExpressionId,
}

#[derive(Clone)]
pub(crate) struct CounterBreakPlan<B> {
    pub(crate) prefix: Option<ExpressionId>,
    pub(crate) control: ExpressionId,
    pub(crate) condition: ExpressionId,
    pub(crate) flag: B,
    pub(crate) body: StatementId,
    pub(crate) exit: BreakPlan,
}

#[derive(Clone)]
pub(crate) struct CounterPlan<B> {
    pub(crate) counter: B,
    pub(crate) rounds: B,
    pub(crate) initializer: ExpressionId,
    pub(crate) initial_statement: StatementId,
    pub(crate) condition: ExpressionId,
    pub(crate) update: StatementId,
    pub(crate) decrement: ExpressionId,
    pub(crate) decrement_operand: ExpressionId,
}

#[derive(Clone)]
pub(crate) struct Plan<B> {
    pub(crate) source: SourceId,
    pub(crate) loop_statement: StatementId,
    pub(crate) body: StatementId,
    pub(crate) callable: ItemId,
    pub(crate) marker: Span,
    pub(crate) binding: B,
    pub(crate) root: B,
    pub(crate) initializer: ExpressionId,
    pub(crate) source_call: ExpressionId,
    pub(crate) source_argument: ExpressionId,
    pub(crate) consumers: Vec<(StatementId, ExpressionId, ExpressionId)>,
}

use super::loop_no_carry_kernel::{
    NoCarryState, allows_acquire, can_finish_by, transition_acquired, transition_claim_by,
    transition_close_by, transition_complete_by, transition_prepare_return_by,
    transition_released_by, transition_removed_by, transition_removing_by,
};

pub(crate) struct ScopeTicket {
    identity: Rc<()>,
    body: StatementId,
}
pub(crate) struct ReturnTicket<S> {
    identity: Rc<()>,
    index: usize,
    expected: S,
}
pub(crate) struct Returned<S> {
    identity: Rc<()>,
    index: usize,
    actual: S,
}
pub(crate) struct EndTicket {
    identity: Rc<()>,
}

pub(crate) struct Frame<S, B> {
    identity: Rc<()>,
    entry: S,
    plan: Plan<B>,
    live: Option<S>,
    state: NoCarryState,
}

impl<S: Clone + PartialEq, B: Copy + Eq> Frame<S, B> {
    pub(crate) fn new(plan: Plan<B>, entry: S) -> Self {
        let valid = !plan.consumers.is_empty()
            && plan.binding != plan.root
            && plan.initializer == plan.source_call
            && plan
                .consumers
                .iter()
                .enumerate()
                .all(|(i, (statement, call, argument))| {
                    call != argument
                        && *call != plan.initializer
                        && plan.consumers[..i]
                            .iter()
                            .all(|(s, c, a)| s != statement && c != call && a != argument)
                });
        Self {
            identity: Rc::new(()),
            entry,
            plan,
            live: None,
            state: NoCarryState::new(valid),
        }
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.state.is_closed()
    }

    pub(crate) fn plan(&self) -> &Plan<B> {
        &self.plan
    }

    pub(crate) fn claim(&mut self, scope: StatementId, state: &S) -> Option<ScopeTicket> {
        self.state =
            transition_claim_by(self.state, scope == self.plan.body, || *state == self.entry);
        if !self.state.valid {
            return None;
        }
        Some(ScopeTicket {
            identity: self.identity.clone(),
            body: scope,
        })
    }

    pub(crate) fn allows(&self, binding: B, initializer: ExpressionId, marker: Span) -> bool {
        allows_acquire(
            self.state,
            binding == self.plan.binding,
            initializer == self.plan.initializer,
            marker == self.plan.marker,
        )
    }

    pub(crate) fn acquired(&mut self, binding: B, live: S, exact: bool) {
        #[cfg(test)]
        if tests::at(1) {
            return;
        }
        self.state = transition_acquired(self.state, exact, binding == self.plan.binding);
        if self.state.valid {
            self.live = Some(live);
        }
    }

    pub(crate) fn prepare_return(
        &mut self,
        call: ExpressionId,
        _before: &S,
        expected: &S,
        exact: bool,
    ) -> Option<ReturnTicket<S>> {
        // `exact` certifies actual temporary-call facts against `before`; only their
        // removal may reconstruct the frozen binding-live state.
        let next = self.state.next;
        self.state = transition_prepare_return_by(
            self.state,
            exact,
            || {
                self.plan
                    .consumers
                    .get(next)
                    .is_some_and(|(_, c, _)| *c == call)
            },
            || self.live.as_ref() == Some(expected),
        );
        if !self.state.valid {
            return None;
        }
        Some(ReturnTicket {
            identity: self.identity.clone(),
            index: self.state.next,
            expected: expected.clone(),
        })
    }

    pub(crate) fn released(
        &mut self,
        ticket: ReturnTicket<S>,
        actual: Option<&S>,
    ) -> Option<Returned<S>> {
        #[cfg(test)]
        if tests::at(2) {
            return None;
        }
        self.state = transition_released_by(
            self.state,
            Rc::ptr_eq(&ticket.identity, &self.identity),
            ticket.index == self.state.next,
            || actual == Some(&ticket.expected) && actual == self.live.as_ref(),
        );
        if !self.state.valid {
            return None;
        }
        Some(Returned {
            identity: self.identity.clone(),
            index: self.state.next,
            actual: ticket.expected,
        })
    }

    pub(crate) fn complete(&mut self, returned: Returned<S>, actual: &S, normal: bool) {
        #[cfg(test)]
        if tests::at(3) {
            return;
        }
        self.state = transition_complete_by(
            self.state,
            normal,
            Rc::ptr_eq(&returned.identity, &self.identity),
            returned.index == self.state.next,
            || returned.actual == *actual && self.live.as_ref() == Some(actual),
        );
    }

    pub(crate) fn removing(
        &mut self,
        binding: B,
        statement: StatementId,
        before: &S,
    ) -> Option<EndTicket> {
        self.state = transition_removing_by(
            self.state,
            self.plan.consumers.len(),
            binding == self.plan.binding,
            || {
                self.plan
                    .consumers
                    .last()
                    .is_some_and(|(s, _, _)| *s == statement)
            },
            || self.live.as_ref() == Some(before),
        );
        if !self.state.valid {
            return None;
        }
        Some(EndTicket {
            identity: self.identity.clone(),
        })
    }

    pub(crate) fn removed(&mut self, ticket: EndTicket, after: &S, exact: bool) {
        #[cfg(test)]
        let ticket = if tests::at(4) {
            EndTicket {
                identity: Rc::new(()),
            }
        } else {
            ticket
        };
        self.state = transition_removed_by(
            self.state,
            exact,
            Rc::ptr_eq(&ticket.identity, &self.identity),
            || *after == self.entry,
        );
    }

    pub(crate) fn close(
        &mut self,
        scope: Option<ScopeTicket>,
        normal: Option<&S>,
        only_normal: bool,
        exact_facts: bool,
    ) -> bool {
        #[cfg(test)]
        let scope = if tests::at(5) { None } else { scope };
        let scope_matches = scope.is_some_and(|ticket| {
            Rc::ptr_eq(&ticket.identity, &self.identity) && ticket.body == self.plan.body
        });
        self.state =
            transition_close_by(self.state, only_normal, exact_facts, scope_matches, || {
                normal == Some(&self.entry)
            });
        self.state.valid
    }

    pub(crate) fn finish(
        self,
        normal: Option<&S>,
        only_normal: bool,
        exact_facts: bool,
    ) -> Option<Plan<B>> {
        #[cfg(test)]
        let normal = if tests::at(6) { None } else { normal };
        can_finish_by(self.state, only_normal, exact_facts, || {
            normal == Some(&self.entry)
        })
        .then_some(self.plan)
    }
}
