//! The exact asymmetric terminal family, privately observed before existing drains.
use super::super::inline_range_custody::conditional_custody_tracker::{RangeUse, Site};
use super::*;
use crate::ownership_checking::{
    LoanKind, RangeUseSite, UnitDropFact, UnitDropPoint, UnitDropTarget,
    UnitIterationCleanupAction, UnitLoanFact, UnitLoanTarget, UnitValueDeliveryKind,
};
use crate::type_checking::UnitExpressionId as Expr;

#[derive(Clone, Debug, PartialEq, Eq)]
/// Verified ownership for a synchronous List and Range with an early return between operands.
pub struct Seal {
    pub(super) site: Site,
    operands: Operands,
    pub(super) range: RangeUse,
    pub(super) drops: [UnitDropFact; 2],
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Operands {
    ListFirst {
        list: [UnitLoanFact; 2],
        range: [UnitLoanFact; 3],
    },
    RangeFirst {
        range: [UnitLoanFact; 3],
        list: [UnitLoanFact; 2],
    },
}

impl Seal {
    /// The one synchronous consumer.
    pub const fn outer(&self) -> Expr {
        self.site.outer
    }
    /// The real first operand, actual conditional, and actual continuing carrier.
    pub const fn operands(&self) -> [Expr; 3] {
        if self.site.range_first {
            [self.site.carrier, self.site.control, self.site.list[0]]
        } else {
            [self.site.list[0], self.site.control, self.site.carrier]
        }
    }
    /// The exact bare Return before any second operand is formed.
    pub const fn early_exit(&self) -> Expr {
        self.site.exit
    }
    /// The sole already acquired owner chain and its exact owner drop.
    pub fn early_left(&self) -> Option<(&[UnitLoanFact; 2], UnitDropFact)> {
        let Operands::ListFirst { list, .. } = &self.operands else {
            return None;
        };
        Some((list, self.drops[1]))
    }
    /// The actual normal carrier upstream loan from the checked source.
    pub fn source_pair(&self) -> [Expr; 2] {
        self.site.upstream
    }

    /// Proof whose Range is active before evaluating the second operand.
    pub fn range_first(
        &self,
    ) -> Option<(&[UnitLoanFact; 3], &[UnitLoanFact; 2], &[UnitDropFact; 2])> {
        let Operands::RangeFirst { range, list } = &self.operands else {
            return None;
        };
        Some((range, list, &self.drops))
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn matches_range_first(
        &self,
        outer: Expr,
        site: &Site,
        prefix: &[UnitLoanFact; 3],
        list: &[UnitLoanFact; 2],
    ) -> bool {
        self.site.outer == outer
            && site == &self.site
            && self
                .range_first()
                .is_some_and(|(range, right, _)| range == prefix && right == list)
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn matches(
        &self,
        outer: Expr,
        site: &Site,
        left: &[UnitLoanFact; 2],
        range: &RangeUse,
    ) -> bool {
        let [UnitLoanTarget::Place(first), UnitLoanTarget::Place(second)] = &site.origins else {
            return false;
        };
        self.site.outer == outer
            && site == &self.site
            && matches!(&self.operands, Operands::ListFirst {list, ..} if list == left)
            && range == &self.range
            && self
                .drops
                .iter()
                .all(|drop| drop.point() == UnitDropPoint::ControlTransfer(site.exit))
            && self.drops.map(UnitDropFact::target)
                == [
                    UnitDropTarget::Named(second.root()),
                    UnitDropTarget::Named(first.root()),
                ]
    }
}

#[derive(Default)]
pub(super) struct Capture {
    sites: BTreeMap<Expr, Site>,
    by_exit: BTreeMap<Expr, Expr>,
    terminals: BTreeMap<Expr, Vec<Terminal>>,
    poisoned: bool,
}

#[derive(Debug)]
struct Terminal {
    point: UnitDropPoint,
    operands: TerminalOperands,
}

#[derive(Debug)]
enum TerminalOperands {
    ListFirst {
        list: [UnitLoanFact; 2],
        range: Option<[UnitLoanFact; 3]>,
    },
    RangeFirst {
        range: [UnitLoanFact; 3],
        list: Option<[UnitLoanFact; 2]>,
    },
}

impl Capture {
    pub(super) fn new<'a>(sites: impl Iterator<Item = &'a Site>) -> Self {
        let mut out = Self::default();
        for site in sites {
            out.poisoned |= out.sites.insert(site.outer, site.clone()).is_some();
            out.poisoned |= out.by_exit.insert(site.exit, site.outer).is_some();
        }
        out
    }
}

impl DropPlanner<'_, '_> {
    pub(super) fn capture_conditional_terminal(
        &mut self,
        point: UnitDropPoint,
        state: &ValueState,
    ) {
        let (outer, early) = match point {
            UnitDropPoint::CallReturn(outer) => (outer, false),
            UnitDropPoint::ControlTransfer(exit) => {
                let Some(&outer) = self.conditional_ranges.by_exit.get(&exit) else {
                    return;
                };
                (outer, true)
            }
            _ => return,
        };
        let Some(site) = self.conditional_ranges.sites.get(&outer) else {
            return;
        };
        if let Some(row) = self.qualified_conditional_terminal(site, point, early, state) {
            self.conditional_ranges
                .terminals
                .entry(outer)
                .or_default()
                .push(row);
        } else {
            self.conditional_ranges.poisoned = true;
        }
    }

    fn qualified_conditional_terminal(
        &self,
        site: &Site,
        point: UnitDropPoint,
        early: bool,
        state: &ValueState,
    ) -> Option<Terminal> {
        for target in &site.origins {
            let UnitLoanTarget::Place(root) = target else {
                return None;
            };
            state.position(root.root())?;
        }
        if site.range_first {
            return Self::qualified_range_first(site, point, early, state);
        }
        let mut pending = state
            .pending_loans
            .iter()
            .filter_map(|pending| match &pending.0 {
                UnitIterationCleanupAction::EndCallLoan(loan) if loan.call() == site.outer => {
                    Some(loan)
                }
                _ => None,
            });
        let left = pending.next()?;
        let mut sources = state
            .borrow_call_transports
            .iter()
            .filter_map(|p| p.mixed_range_source(site.outer, site.list[0]));
        let source = sources.next()?;
        if sources.next().is_some()
            || left.argument() != site.list[0]
            || left.target() != &site.origins[0]
            || (source.call(), source.argument()) != (site.list[0], site.list[1])
            || source.target() != left.target()
            || [left, source]
                .iter()
                .any(|loan| loan.kind() != LoanKind::Shared)
        {
            return None;
        }
        let range = state
            .paired_range_associations
            .conditional_range_sources(site.outer, site.carrier);
        let right = if early {
            if pending.next().is_some()
                || state
                    .paired_range_associations
                    .has_conditional_range_association(site.outer, site.carrier)
            {
                return None;
            }
            None
        } else {
            let wrapper = pending.next()?;
            let [source, upstream] = range?;
            if pending.next().is_some()
                || wrapper.argument() != site.control
                || wrapper.target() != &UnitLoanTarget::Temporary(site.control)
                || (source.call(), source.argument()) != (site.carrier, site.upstream[0])
                || [upstream.call(), upstream.argument()] != site.upstream
                || [source, upstream]
                    .iter()
                    .any(|loan| loan.target() != &site.origins[1])
                || [wrapper, source, upstream]
                    .iter()
                    .any(|loan| loan.kind() != LoanKind::Shared)
            {
                return None;
            }
            Some([wrapper.clone(), source.clone(), upstream.clone()])
        };
        Some(Terminal {
            point,
            operands: TerminalOperands::ListFirst {
                list: [left.clone(), source.clone()],
                range: right,
            },
        })
    }

    fn qualified_range_first(
        site: &Site,
        point: UnitDropPoint,
        early: bool,
        state: &ValueState,
    ) -> Option<Terminal> {
        if state.pending_temporaries.iter().any(|pending| {
            pending.holds_borrowed_temporary(site.outer.expression(), site.control.expression())
        }) {
            return None;
        }
        let [protection, source, upstream] = state
            .paired_range_associations
            .mixed_range_member(site.outer, site.carrier)?;
        let origin = |row: &UnitLoanFact, n| {
            row.kind() == LoanKind::Shared
                && row.target() == &site.origins[n]
                && row.call().source_unit() == site.outer.source_unit()
                && row.argument().source_unit() == site.outer.source_unit()
        };
        if (protection.call(), protection.argument()) != (site.outer, site.carrier)
            || (source.call(), source.argument()) != (site.carrier, site.upstream[0])
            || [upstream.call(), upstream.argument()] != site.upstream
            || ![protection, source, upstream]
                .into_iter()
                .all(|loan| origin(loan, 0))
        {
            return None;
        }
        let mut pending = state.pending_loans.iter().filter_map(|row| match &row.0 {
            UnitIterationCleanupAction::EndCallLoan(loan) if loan.call() == site.outer => {
                Some(loan)
            }
            _ => None,
        });
        if pending.next()? != protection {
            return None;
        }
        let mut sources = state
            .borrow_call_transports
            .iter()
            .filter_map(|row| row.mixed_range_source(site.outer, site.control));
        let list = if early {
            if pending.next().is_some() || sources.next().is_some() {
                return None;
            }
            None
        } else {
            let child = pending.next()?;
            let right = sources.next()?;
            if pending.next().is_some()
                || sources.next().is_some()
                || child.argument() != site.control
                || [right.call(), right.argument()] != site.list
                || ![child, right].into_iter().all(|loan| origin(loan, 1))
            {
                return None;
            }
            Some([child.clone(), right.clone()])
        };
        Some(Terminal {
            point,
            operands: TerminalOperands::RangeFirst {
                range: [protection.clone(), source.clone(), upstream.clone()],
                list,
            },
        })
    }

    /// The already evaluated conditional delivers only its actual borrowed source.
    /// Return true iff pending loan registration has taken place in this method.
    pub(super) fn register_conditional_borrow_operand(
        &mut self,
        call: crate::ast::ExpressionId,
        argument: crate::ast::ExpressionId,
        kind: UnitCallArgumentOwnershipKind,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        if kind != UnitCallArgumentOwnershipKind::SharedLoan {
            return Ok(false);
        }
        let outer = self.checker.unit_expression(call);
        let control = self.checker.unit_expression(argument);
        let Some(site) = self
            .conditional_ranges
            .sites
            .get(&outer)
            .filter(|site| site.range_first && site.control == control)
            .cloned()
        else {
            return Ok(false);
        };
        if state
            .pending_temporaries
            .iter()
            .any(|p| p.holds_borrowed_temporary(call, argument))
        {
            return Ok(false);
        }
        let start = state.pending_loans.len();
        self.register_iteration_pending_loans(call, argument, state);
        let appended = matches!(&state.pending_loans[start..], [row]
            if matches!(&row.0, UnitIterationCleanupAction::EndCallLoan(loan)
                if (loan.call(), loan.argument()) == (outer, control)
                    && loan.kind() == LoanKind::Shared && loan.target() == &site.origins[1]));
        if !appended || site.origins.iter().any(|origin| !matches!(origin,UnitLoanTarget::Place(p) if state.position(p.root()).is_some()))
            || Self::qualified_range_first(&site, UnitDropPoint::CallReturn(outer), false, state).is_none()
        {
            self.register_borrow_temporary_argument(call,argument,kind,state)?;
        }
        Ok(true)
    }

    pub(super) fn seal_conditional_ranges(&self, drops: &[UnitDropFact]) -> Vec<Seal> {
        let observed = &self.conditional_ranges;
        if observed.sites.is_empty()
            || observed.poisoned
            || observed.sites.len() != observed.terminals.len()
        {
            return Vec::new();
        }
        let mut ordered_drops = BTreeMap::<Expr, Vec<_>>::new();
        for row in drops {
            if let UnitDropPoint::ControlTransfer(exit) = row.point()
                && observed.by_exit.contains_key(&exit)
            {
                ordered_drops.entry(exit).or_default().push(*row);
            }
        }
        let mut moves = BTreeMap::<Expr, Option<_>>::new();
        let expected_moves = observed
            .sites
            .values()
            .filter_map(|site| site.moves)
            .flatten()
            .collect::<BTreeSet<_>>();
        for delivery in self.checker.value_deliveries.iter() {
            if expected_moves.contains(&delivery.argument()) {
                moves
                    .entry(delivery.argument())
                    .and_modify(|value| *value = None)
                    .or_insert(Some(delivery));
            }
        }
        observed
            .sites
            .iter()
            .map(|(outer, site)| {
                let [early, normal] = observed.terminals.get(outer)?.as_slice() else {
                    return None;
                };
                if early.point != UnitDropPoint::ControlTransfer(site.exit)
                    || normal.point != UnitDropPoint::CallReturn(site.outer)
                {
                    return None;
                }
                let operands = match (&early.operands, &normal.operands) {
                    (
                        TerminalOperands::ListFirst {
                            list: a,
                            range: None,
                        },
                        TerminalOperands::ListFirst {
                            list: b,
                            range: Some(range),
                        },
                    ) if !site.range_first && a == b => Operands::ListFirst {
                        list: a.clone(),
                        range: range.clone(),
                    },
                    (
                        TerminalOperands::RangeFirst {
                            range: a,
                            list: None,
                        },
                        TerminalOperands::RangeFirst {
                            range: b,
                            list: Some(list),
                        },
                    ) if site.range_first && a == b => Operands::RangeFirst {
                        range: a.clone(),
                        list: list.clone(),
                    },
                    _ => return None,
                };
                let range = self.range_use(site.carrier.expression())?;
                let [
                    UnitLoanTarget::Place(left),
                    UnitLoanTarget::Place(right_root),
                ] = &site.origins
                else {
                    return None;
                };
                if range.site() != RangeUseSite::Call(site.outer)
                    || range.origin() != &site.origins[usize::from(!site.range_first)]
                    || left == right_root
                {
                    return None;
                }
                let drops =
                    <[UnitDropFact; 2]>::try_from(ordered_drops.get(&site.exit)?.as_slice())
                        .ok()?;
                if drops.map(UnitDropFact::target)
                    != [
                        UnitDropTarget::Named(right_root.root()),
                        UnitDropTarget::Named(left.root()),
                    ]
                {
                    return None;
                }
                let [first, second] = site.moves?;
                let a = moves.get(&first)?.as_ref()?;
                let b = moves.get(&second)?.as_ref()?;
                if a.span().end() > b.span().start()
                    || [(*a, left), (*b, right_root)]
                        .iter()
                        .any(|(delivery, root)| {
                            delivery.kind() != UnitValueDeliveryKind::Move
                                || delivery.place() != Some(*root)
                        })
                {
                    return None;
                }
                Some(Seal {
                    site: site.clone(),
                    operands,
                    range: range.clone(),
                    drops,
                })
            })
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default()
    }
}
