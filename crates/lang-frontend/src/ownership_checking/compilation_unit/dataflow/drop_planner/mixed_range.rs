//! A mixed terminal joins the actual transported List and Range association.
use super::super::super::paired_range_retirement::Terminal;
use super::super::super::same_backing_range_retirement::{Chains, ListRangeChains, TerminalSeal};
use super::super::inline_range_custody::mixed_return::MixedRangeSite;
use super::{DropPlanner, ValueState};
use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::{
        LoanKind, PairedRangeRetirement, UnitDropPoint, UnitDropTarget,
        UnitIterationCleanupAction as Action, UnitLoanFact, UnitLoanTarget,
    },
    type_checking::UnitExpressionId,
};
use std::collections::BTreeMap;

type ListUse = crate::ownership_checking::BorrowCallUseFact<
    UnitExpressionId,
    UnitSymbolId,
    UnitLoanTarget,
    UnitDropPoint,
>;
type RangeUse = crate::ownership_checking::RangeUseFact<UnitExpressionId, UnitLoanTarget>;

fn record_unique<'a, T>(
    rows: &mut BTreeMap<UnitExpressionId, Option<&'a T>>,
    outer: UnitExpressionId,
    fact: &'a T,
) {
    rows.entry(outer)
        .and_modify(|row| *row = None)
        .or_insert(Some(fact));
}

#[derive(PartialEq, Eq)]
struct Operands {
    list_child: UnitLoanFact,
    list_source: UnitLoanFact,
    range_child: UnitLoanFact,
    range_source: UnitLoanFact,
    upstream: UnitLoanFact,
}

impl Operands {
    fn matches_checked_sources(&self, left_fact: &ListUse, right_fact: &RangeUse) -> bool {
        let left = &self.list_source;
        let right = &self.range_source;
        let upstream = &self.upstream;
        left_fact.argument() == left.call()
            && left_fact.origin() == left.target()
            && left_fact.source_loan().call() == left.call()
            && left_fact.source_loan().argument() == left.argument()
            && right_fact.expression() == right.call()
            && right_fact.origin() == right.target()
            && right_fact.source_loan().call() == right.call()
            && right_fact.source_loan().argument() == right.argument()
            && right_fact.upstream_source_loan().is_some_and(|loan| {
                loan.call() == upstream.call() && loan.argument() == upstream.argument()
            })
    }

    fn capture(site: &MixedRangeSite, state: &ValueState) -> Option<Self> {
        let [list_child, range_child] = state
            .pending_loans
            .iter()
            .filter_map(|pending| match &pending.0 {
                Action::EndCallLoan(loan) if loan.call() == site.outer => Some(loan),
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            return None;
        };
        let [list_source] = state
            .borrow_call_transports
            .iter()
            .filter_map(|pending| pending.mixed_range_source(site.outer, site.left))
            .collect::<Vec<_>>()[..]
        else {
            return None;
        };
        let [range_bound, range_source, upstream] = state
            .paired_range_associations
            .mixed_range_member(site.outer, site.carrier)?;
        let origin = |loan: &UnitLoanFact, root| {
            loan.kind() == LoanKind::Shared
                && loan.call().source_unit() == site.outer.source_unit()
                && loan.argument().source_unit() == site.outer.source_unit()
                && matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == root)
        };
        (site
            .origins
            .iter()
            .all(|&root| state.position(root).is_some())
            && list_child.argument() == site.left
            && list_source.call() == site.left
            && range_child.argument() == site.carrier
            && range_child == range_bound
            && range_source.call() == site.carrier
            && range_source.argument() == site.upstream
            && upstream.call() == site.upstream
            && [list_child, list_source]
                .into_iter()
                .all(|loan| origin(loan, site.origins[0]))
            && [range_child, range_source, upstream]
                .into_iter()
                .all(|loan| origin(loan, site.origins[1])))
        .then(|| Self {
            list_child: list_child.clone(),
            list_source: list_source.clone(),
            range_child: range_child.clone(),
            range_source: range_source.clone(),
            upstream: upstream.clone(),
        })
    }
}

#[derive(Default)]
pub(super) struct MixedRanges {
    by_exit: BTreeMap<UnitExpressionId, Option<UnitExpressionId>>,
    by_move: BTreeMap<UnitExpressionId, Option<(UnitExpressionId, UnitSymbolId)>>,
    edges: BTreeMap<UnitExpressionId, Vec<(UnitDropPoint, Operands)>>,
    moves: BTreeMap<UnitExpressionId, Vec<UnitSymbolId>>,
}

impl MixedRanges {
    pub(super) fn new(sites: &BTreeMap<UnitExpressionId, Option<MixedRangeSite>>) -> Self {
        let mut tracker = Self::default();
        for site in sites.values().flatten() {
            tracker
                .by_exit
                .entry(site.exit)
                .and_modify(|row| *row = None)
                .or_insert(Some(site.outer));
            let Some(moves) = site.moves else { continue };
            for (operand, root) in moves.into_iter().zip(site.origins) {
                tracker
                    .by_move
                    .entry(operand)
                    .and_modify(|row| *row = None)
                    .or_insert(Some((site.outer, root)));
            }
        }
        tracker
    }

    pub(super) fn moved(&mut self, operand: UnitExpressionId, root: UnitSymbolId) {
        if let Some(Some((outer, expected))) = self.by_move.get(&operand).copied()
            && expected == root
        {
            self.moves.entry(outer).or_default().push(root);
        }
    }
}

impl DropPlanner<'_, '_> {
    pub(super) fn capture_mixed_range_terminal(
        &mut self,
        point: UnitDropPoint,
        state: &ValueState,
    ) {
        self.capture_conditional_terminal(point, state);
        if let Some(scope) = self.active_same_backing_scope
            && scope.mixed()
            && let Some(Some(site)) = self
                .checker
                .mixed_single_backing_sites
                .get(&scope.consumer())
            && (point == UnitDropPoint::ControlTransfer(site.exit)
                || point == UnitDropPoint::CallReturn(site.outer))
            && let Some(operands) = Operands::capture(site, state)
        {
            let list = [operands.list_source, operands.list_child];
            let range = [
                operands.upstream,
                operands.range_source,
                operands.range_child,
            ];
            let mut keys = std::collections::BTreeSet::new();
            if list
                .iter()
                .chain(&range)
                .all(|row| keys.insert((row.call(), row.argument())))
            {
                scope.terminal(TerminalSeal {
                    point,
                    control: site.control,
                    owner: site.origins[0],
                    chains: Chains::ListRange(Box::new(ListRangeChains { list, range })),
                });
            }
        }
        let outer = match point {
            UnitDropPoint::CallReturn(call) => call,
            UnitDropPoint::ControlTransfer(exit) => {
                let Some(Some(outer)) = self.mixed_ranges.by_exit.get(&exit).copied() else {
                    return;
                };
                outer
            }
            _ => return,
        };
        let Some(Some(site)) = self.checker.mixed_range_returns.get(&outer) else {
            return;
        };
        if let Some(operands) = Operands::capture(site, state) {
            self.mixed_ranges
                .edges
                .entry(outer)
                .or_default()
                .push((point, operands));
        }
    }

    pub(super) fn finish_mixed_ranges(
        &mut self,
        drops: &BTreeMap<UnitExpressionId, Vec<UnitDropTarget>>,
    ) -> Vec<PairedRangeRetirement> {
        if self.mixed_ranges.edges.is_empty() {
            return Vec::new();
        }
        let mut lists = BTreeMap::new();
        let mut ranges = BTreeMap::new();
        for fact in &self.checker.borrow_results.call_uses {
            if self.mixed_ranges.edges.contains_key(&fact.call()) {
                record_unique(&mut lists, fact.call(), fact);
            }
        }
        for fact in &self.checker.borrow_results.range_uses {
            if let crate::ownership_checking::RangeUseSite::Call(outer) = fact.site()
                && self.mixed_ranges.edges.contains_key(&outer)
            {
                record_unique(&mut ranges, outer, fact);
            }
        }
        std::mem::take(&mut self.mixed_ranges.edges)
            .into_iter()
            .filter_map(|(outer, rows)| {
                let Some(Some(site)) = self.checker.mixed_range_returns.get(&outer) else {
                    return None;
                };
                let [(early, left), (normal, right)] = rows.as_slice() else {
                    return None;
                };
                if left != right
                    || !left.matches_checked_sources(
                        lists.get(&outer).copied().flatten()?,
                        ranges.get(&outer).copied().flatten()?,
                    )
                    || self.mixed_ranges.moves.get(&outer)?.as_slice() != site.origins
                {
                    return None;
                }
                let children = [left.list_child.clone(), left.range_child.clone()];
                let real = |point| Terminal {
                    point,
                    control: site.control,
                    children: children.clone(),
                };
                PairedRangeRetirement::join(
                    outer,
                    site.exit,
                    &real(*early),
                    &real(*normal),
                    drops.get(&site.exit)?,
                )
                .map(PairedRangeRetirement::into_mixed)
            })
            .collect()
    }

    pub(super) fn has_mixed_range_edges(&self) -> bool {
        !self.mixed_ranges.edges.is_empty()
    }
}
