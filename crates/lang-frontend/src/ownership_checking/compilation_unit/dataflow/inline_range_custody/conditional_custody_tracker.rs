//! Source-local transactional book for a future conditional Borrow operand producer.
//! Dormant until the complete planner seal and its consumer can ship together.
use crate::{
    name_resolution::SourceUnitId,
    ownership_checking::{LoanKind, RangeUseFact, RangeUseSite, UnitLoanFact, UnitLoanTarget},
    type_checking::UnitExpressionId as Expr,
};
use std::collections::BTreeMap;

#[cfg(test)]
thread_local! {
    static REJECT_COMPLETED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn reject_completed_transaction() -> bool {
    REJECT_COMPLETED.with(|flag| flag.replace(false))
}

#[cfg(test)]
pub(in crate::ownership_checking::compilation_unit::dataflow) fn reject_completed_for_test<T>(
    run: impl FnOnce() -> T,
) -> T {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            REJECT_COMPLETED.with(|flag| flag.set(self.0));
        }
    }
    let _reset = Reset(REJECT_COMPLETED.with(|flag| flag.replace(true)));
    let result = run();
    assert!(
        !REJECT_COMPLETED.with(|flag| flag.get()),
        "actual transaction must complete before the injected rejection"
    );
    result
}

pub(in crate::ownership_checking::compilation_unit::dataflow) type RangeUse =
    RangeUseFact<Expr, UnitLoanTarget>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::ownership_checking::compilation_unit::dataflow) struct Site {
    pub range_first: bool,
    pub outer: Expr,
    pub list: [Expr; 2], // returned borrowing call, then its original operand
    pub control: Expr,
    pub exit: Expr,
    pub carrier: Expr,
    pub upstream: [Expr; 2],
    pub origins: [UnitLoanTarget; 2],
    pub moves: Option<[Expr; 2]>,
    arm: Option<crate::ast::StatementId>,
}

impl Site {
    fn locators(&self) -> [Expr; 3] {
        [self.control, self.exit, self.carrier]
    }

    fn well_qualified(&self, source: SourceUnitId) -> bool {
        let ids = [
            self.outer,
            self.list[0],
            self.list[1],
            self.control,
            self.exit,
            self.carrier,
            self.upstream[0],
            self.upstream[1],
        ];
        ids.iter()
            .enumerate()
            .all(|(slot, id)| id.source_unit() == source && !ids[..slot].contains(id))
            && self.origins[0] != self.origins[1]
            && self.origins.iter().all(|target| {
                matches!(target, UnitLoanTarget::Place(place)
                if place.is_root() && place.root().source_unit() == source)
            })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Phase {
    Pending,
    Left([UnitLoanFact; 2]),
    Delivered {
        left: [UnitLoanFact; 2],
        range: RangeUse,
    },
    RangePrefix([UnitLoanFact; 3]),
    RangeFirstDelivered {
        prefix: Box<[UnitLoanFact; 3]>,
        list: [UnitLoanFact; 2],
    },
    Poisoned,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Row {
    site: Site,
    phase: Phase,
}

enum Undo {
    Row(Expr, Option<Box<Row>>),
    Locator(Expr),
}

pub(in crate::ownership_checking::compilation_unit::dataflow) struct Tracker {
    source: SourceUnitId,
    rows: BTreeMap<Expr, Row>,
    locators: BTreeMap<Expr, Expr>,
    undo: Vec<Undo>,
}

impl Tracker {
    fn new(source: SourceUnitId) -> Self {
        Self {
            source,
            rows: BTreeMap::new(),
            locators: BTreeMap::new(),
            undo: Vec::new(),
        }
    }

    fn checkpoint(&self) -> usize {
        self.undo.len()
    }

    fn rollback(&mut self, checkpoint: usize) {
        assert!(checkpoint <= self.undo.len());
        while self.undo.len() > checkpoint {
            match self.undo.pop().unwrap() {
                Undo::Row(outer, Some(previous)) => {
                    self.rows.insert(outer, *previous);
                }
                Undo::Row(outer, None) => {
                    self.rows.remove(&outer);
                }
                Undo::Locator(id) => {
                    self.locators.remove(&id);
                }
            }
        }
    }

    fn set(&mut self, row: Row) {
        let outer = row.site.outer;
        let previous = self.rows.insert(outer, row).map(Box::new);
        self.undo.push(Undo::Row(outer, previous));
    }

    fn poison(&mut self, outer: Expr) {
        if let Some(previous) = self.rows.get(&outer)
            && previous.phase != Phase::Poisoned
        {
            self.set(Row {
                site: previous.site.clone(),
                phase: Phase::Poisoned,
            });
        }
    }

    /// Caller is the exact typed checker; failed registration cannot confer authority.
    fn expect(&mut self, site: Site) -> bool {
        if !site.well_qualified(self.source) {
            return false;
        }
        let collisions = site.locators().map(|id| self.locators.get(&id).copied());
        if self.rows.contains_key(&site.outer) || collisions.iter().any(Option::is_some) {
            for outer in collisions.into_iter().flatten().chain([site.outer]) {
                self.poison(outer);
            }
            if !self.rows.contains_key(&site.outer) {
                self.set(Row {
                    site,
                    phase: Phase::Poisoned,
                });
            }
            return false;
        }
        for locator in site.locators() {
            self.locators.insert(locator, site.outer);
            self.undo.push(Undo::Locator(locator));
        }
        self.set(Row {
            site,
            phase: Phase::Pending,
        });
        true
    }

    /// This operates on the actual arg0 append window, not historical Unit loans.
    fn observe_left(&mut self, outer: Expr, fresh: &[UnitLoanFact]) -> bool {
        let Some(row) = self.rows.get(&outer) else {
            return false;
        };
        let [left, operand] = row.site.list;
        let exact = |call, argument| {
            let mut matches = fresh.iter().filter(|loan| {
                loan.call() == call
                    && loan.argument() == argument
                    && loan.kind() == LoanKind::Shared
                    && loan.target() == &row.site.origins[0]
            });
            let loan = matches.next()?;
            matches.next().is_none().then_some(loan)
        };
        if row.phase != Phase::Pending {
            self.poison(outer);
            return false;
        }
        let (Some(child), Some(source)) = (exact(outer, left), exact(left, operand)) else {
            self.poison(outer);
            return false;
        };
        if child.begin_span() == source.begin_span() {
            self.poison(outer);
            return false;
        }
        self.set(Row {
            site: row.site.clone(),
            phase: Phase::Left([child.clone(), source.clone()]),
        });
        true
    }

    fn exact_shared(
        fresh: &[UnitLoanFact],
        call: Expr,
        arg: Expr,
        origin: &UnitLoanTarget,
    ) -> Option<UnitLoanFact> {
        let mut rows = fresh.iter().filter(|row| {
            row.call() == call
                && row.argument() == arg
                && row.kind() == LoanKind::Shared
                && row.target() == origin
        });
        let one = rows.next()?;
        rows.next().is_none().then(|| one.clone())
    }

    fn range_prefix(&mut self, outer: Expr, fresh: &[UnitLoanFact]) {
        let row = &self.rows[&outer];
        let site = &row.site;
        let child = Self::exact_shared(fresh, outer, site.carrier, &site.origins[0]);
        let range = Self::exact_shared(fresh, site.carrier, site.upstream[0], &site.origins[0]);
        let upstream =
            Self::exact_shared(fresh, site.upstream[0], site.upstream[1], &site.origins[0]);
        if let (Phase::Pending, Some(child), Some(range), Some(upstream)) =
            (&row.phase, child, range, upstream)
            && child.begin_span() != range.begin_span()
            && range.begin_span() != upstream.begin_span()
            && child.begin_span() != upstream.begin_span()
        {
            self.set(Row {
                site: site.clone(),
                phase: Phase::RangePrefix([child, range, upstream]),
            });
        } else {
            self.poison(outer);
        }
    }

    fn range_first_delivered(&mut self, outer: Expr, fresh: &[UnitLoanFact]) {
        let row = &self.rows[&outer];
        let site = &row.site;
        let child = Self::exact_shared(fresh, outer, site.control, &site.origins[1]);
        let source = Self::exact_shared(fresh, site.list[0], site.list[1], &site.origins[1]);
        if let (Phase::RangePrefix(prefix), Some(child), Some(source)) = (&row.phase, child, source)
            && child.begin_span() != source.begin_span()
        {
            self.set(Row {
                site: site.clone(),
                phase: Phase::RangeFirstDelivered {
                    prefix: Box::new(prefix.clone()),
                    list: [child, source],
                },
            });
        } else {
            self.poison(outer);
        }
    }

    /// Called only on actual arm completion; pass None for a noncontinuing arm.
    fn observe_else(&mut self, control: Expr, arm: u8, continuing: Option<&RangeUse>) -> bool {
        let Some(&outer) = self.locators.get(&control) else {
            return false;
        };
        let row = &self.rows[&outer];
        if row.site.control != control || arm != 1 {
            return false;
        }
        let (Phase::Left(left), Some(range)) = (&row.phase, continuing) else {
            self.poison(outer);
            return false;
        };
        let source = range.source_loan();
        if range.expression() != row.site.carrier
            || range.site() != RangeUseSite::Call(outer)
            || range.origin() != &row.site.origins[1]
            || (source.call(), source.argument()) != (row.site.carrier, row.site.upstream[0])
            || range
                .upstream_source_loan()
                .is_none_or(|upstream| [upstream.call(), upstream.argument()] != row.site.upstream)
        {
            self.poison(outer);
            return false;
        }
        self.set(Row {
            site: row.site.clone(),
            phase: Phase::Delivered {
                left: left.clone(),
                range: range.clone(),
            },
        });
        true
    }
}

mod checker;
mod range_first;
#[cfg(test)]
mod tests;
