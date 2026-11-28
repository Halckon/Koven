//! Scoped dependency association only. The producer rows still retire normally.
//! Only actual pending rows contribute; optional loan-action observation handles
//! are deliberately not part of the product or its eligibility.
pub(in crate::ownership_checking::compilation_unit) mod same_backing;

use super::model::PendingLoan;
use super::{DropPlanner, ValueState};
use crate::{
    ownership_checking::{LoanKind, RangeUseSite, UnitLoanFact},
    type_checking::UnitExpressionId,
};
use std::collections::BTreeMap;

type Site = (UnitExpressionId, UnitExpressionId);

#[derive(Clone, Debug, Default)]
pub(super) struct Associations(BTreeMap<Site, Option<Member>>);

#[derive(Clone, Debug, Default)]
struct Member {
    upstream: Option<UnitLoanFact>,
    source: Option<UnitLoanFact>,
    outer: Option<UnitLoanFact>,
}

impl Associations {
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    pub(super) fn discard_call(&mut self, call: UnitExpressionId) {
        self.0.retain(|(consumer, _), _| *consumer != call);
    }

    pub(super) fn observed_children(&self) -> Vec<UnitLoanFact> {
        let mut members = self.0.values();
        let (Some(Some(left)), Some(Some(right)), None) =
            (members.next(), members.next(), members.next())
        else {
            return Vec::new();
        };
        match (&left.outer, &right.outer) {
            (Some(left), Some(right))
                if left.call() == right.call() && left.target() != right.target() =>
            {
                vec![left.clone(), right.clone()]
            }
            _ => Vec::new(),
        }
    }
}

impl DropPlanner<'_, '_> {
    pub(super) fn observe_range_producer_removal(
        &self,
        loan: &UnitLoanFact,
        state: &mut Associations,
    ) {
        let call = loan.call();
        let fact = self
            .range_use(call.expression())
            .or_else(|| self.range_upstream_index.get(&call).copied());
        let Some(fact) = fact else { return };
        let RangeUseSite::Call(outer) = fact.site() else {
            return;
        };
        let carrier = fact.expression();
        let direct = self
            .checker
            .paired_range_return_site(outer.expression())
            .is_some_and(|([left, right], _, _)| {
                [left.value, right.value].contains(&carrier.expression())
            });
        let direct = direct || self.checker.conditional_checked_range(outer, carrier);
        if outer.source_unit() != call.source_unit()
            || !direct
            || carrier.source_unit() != outer.source_unit()
            || loan.argument().source_unit() != outer.source_unit()
            || loan.target() != fact.origin()
            || loan.kind() != LoanKind::Shared
        {
            return;
        }
        let source = fact.source_loan();
        let Some(upstream) = fact.upstream_source_loan() else {
            return;
        };
        let is_upstream = upstream.call() == call && upstream.argument() == loan.argument();
        let is_source = source.call() == call && source.argument() == loan.argument();
        if is_upstream == is_source
            || source.call() != carrier
            || source.argument() != upstream.call()
        {
            return;
        }
        let slot = state
            .0
            .entry((outer, carrier))
            .or_insert_with(|| Some(Member::default()));
        let Some(member) = slot.as_mut() else { return };
        if is_upstream && member.upstream.is_none() && member.source.is_none() {
            member.upstream = Some(loan.clone());
        } else if is_source && member.upstream.is_some() && member.source.is_none() {
            member.source = Some(loan.clone());
        } else {
            *slot = None;
        }
    }

    pub(super) fn associate_range_outer_loan(&self, child: &UnitLoanFact, state: &mut ValueState) {
        let Some(slot) = state
            .paired_range_associations
            .0
            .get_mut(&(child.call(), child.argument()))
        else {
            return;
        };
        let Some(member) = slot.as_mut() else { return };
        if child.kind() == LoanKind::Shared
            && member.outer.is_none()
            && member.upstream.is_some()
            && member
                .source
                .as_ref()
                .is_some_and(|source| source.target() == child.target())
        {
            member.outer = Some(child.clone());
        } else {
            *slot = None;
        }
    }
}

use super::super::super::paired_range_retirement::{PairedRangeRetirement, Terminal};
use crate::ownership_checking::{UnitDropPoint, UnitIterationCleanupAction as Action};

impl Associations {
    fn take_exact(
        &mut self,
        keys: [Site; 2],
        pending: &[PendingLoan],
    ) -> Option<[UnitLoanFact; 2]> {
        let find = |key| {
            let child = self.0.get(&key)?.as_ref()?.outer.as_ref()?;
            let mut copies = pending.iter().filter_map(|pending| match &pending.0 {
                Action::EndCallLoan(actual) if (actual.call(), actual.argument()) == key => {
                    Some(actual)
                }
                _ => None,
            });
            if copies.next()? != child || copies.next().is_some() {
                return None;
            }
            Some(child.clone())
        };
        let left = find(keys[0])?;
        let right = find(keys[1])?;
        if left == right
            || left.target() == right.target()
            || (left.call(), left.argument()) != keys[0]
            || (right.call(), right.argument()) != keys[1]
        {
            return None;
        }
        for key in keys {
            self.0.remove(&key);
        }
        Some([left, right])
    }
}

impl DropPlanner<'_, '_> {
    pub(super) fn consume_paired_range_terminal(
        &mut self,
        point: UnitDropPoint,
        state: &mut ValueState,
    ) {
        if state.paired_range_associations.0.is_empty() {
            return;
        }
        self.trace_same_backing_terminal(point, state);
        let call = match point {
            UnitDropPoint::CallReturn(call) => call,
            UnitDropPoint::ControlTransfer(_) => {
                let children = state.paired_range_associations.observed_children();
                let [left, right] = children.as_slice() else {
                    return;
                };
                if left.call() != right.call() {
                    return;
                }
                left.call()
            }
            _ => return,
        };
        if call.source_unit() != self.checker.source_unit {
            return;
        }
        let Some((prefix, control, declared_return)) =
            self.checker.paired_range_return_site(call.expression())
        else {
            return;
        };
        if matches!(point, UnitDropPoint::ControlTransfer(actual) if actual != declared_return) {
            return;
        }
        let keys = prefix.map(|arg| (call, self.checker.unit_expression(arg.value)));
        let proof = &mut state.paired_range_associations;
        if let Some(children) = proof.take_exact(keys, &state.pending_loans) {
            self.paired_range_terminals
                .entry(call)
                .or_default()
                .push(Terminal {
                    point,
                    control,
                    children,
                });
        }
    }
}

impl DropPlanner<'_, '_> {
    pub(super) fn paired_range_retirements(
        &mut self,
        drops: &[crate::ownership_checking::UnitDropFact],
    ) -> Vec<PairedRangeRetirement> {
        if self.paired_range_terminals.is_empty() && !self.has_mixed_range_edges() {
            return Vec::new();
        }
        let mut by_exit = BTreeMap::<_, Vec<_>>::new();
        for drop in drops {
            if let UnitDropPoint::ControlTransfer(exit) = drop.point() {
                by_exit.entry(exit).or_default().push(drop.target());
            }
        }
        let mut proofs: Vec<_> = std::mem::take(&mut self.paired_range_terminals)
            .into_iter()
            .filter_map(|(outer, edges)| {
                let [early, normal] = edges.as_slice() else {
                    return None;
                };
                let UnitDropPoint::ControlTransfer(exit) = early.point else {
                    return None;
                };
                PairedRangeRetirement::join(outer, exit, early, normal, by_exit.get(&exit)?)
            })
            .collect();
        proofs.extend(self.finish_mixed_ranges(&by_exit));
        proofs
    }
}

impl Associations {
    pub(super) fn has_conditional_range_association(
        &self,
        outer: UnitExpressionId,
        carrier: UnitExpressionId,
    ) -> bool {
        self.0.contains_key(&(outer, carrier))
    }

    pub(super) fn conditional_range_sources(
        &self,
        outer: UnitExpressionId,
        carrier: UnitExpressionId,
    ) -> Option<[&UnitLoanFact; 2]> {
        let member = self.0.get(&(outer, carrier))?.as_ref()?;
        if member.outer.is_some() {
            return None;
        }
        Some([member.source.as_ref()?, member.upstream.as_ref()?])
    }

    pub(super) fn mixed_range_member(
        &self,
        outer: UnitExpressionId,
        carrier: UnitExpressionId,
    ) -> Option<[&UnitLoanFact; 3]> {
        let row = self.0.get(&(outer, carrier))?.as_ref()?;
        Some([
            row.outer.as_ref()?,
            row.source.as_ref()?,
            row.upstream.as_ref()?,
        ])
    }
}
