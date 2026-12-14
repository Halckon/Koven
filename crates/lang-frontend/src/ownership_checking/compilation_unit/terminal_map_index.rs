//! A Unit-local index into the original published facts, never another source
//! of proof. Unrelated loan rows are visited once and are not retained.
use super::CompilationUnitOwnership;
use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::{LoanKind, TerminalMapSplit, UnitLoanTarget, borrow_result::TerminalKey},
    source::Span,
    type_checking::UnitExpressionId as Id,
};
use std::{collections::HashMap, hash::Hash, sync::Arc};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Slot {
    #[default]
    Missing,
    One(usize),
    Duplicate,
}

impl Slot {
    fn record(&mut self, ordinal: usize) {
        *self = match self {
            Self::Missing => Self::One(ordinal),
            _ => Self::Duplicate,
        };
    }
}

type Rows<K> = HashMap<K, Slot>;

fn row<'a, K: Hash + Eq, T>(index: &Rows<K>, key: K, facts: &'a [T]) -> Option<&'a T> {
    #[cfg(test)]
    tests::count(|w| w.lookups += 1);
    match index.get(&key)? {
        Slot::One(i) => facts.get(*i),
        _ => None,
    }
}

fn fill<K: Hash + Eq>(index: &mut Rows<K>, keys: impl Iterator<Item = K>) {
    for (i, key) in keys.enumerate() {
        #[cfg(test)]
        tests::count(|w| w.visits += 1);
        if let Some(slot) = index.get_mut(&key) {
            slot.record(i);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Index {
    exits: Rows<Id>,
    origins: Rows<Id>,
    forwarded: Rows<Id>,
    loans: Rows<(Id, Id)>,
}

fn transient(key: TerminalKey<Id>) -> Option<Id> {
    match key {
        TerminalKey::Parameter(_) => None,
        TerminalKey::Literal(id) | TerminalKey::Call(id, _) => Some(id),
    }
}

impl Index {
    pub(super) fn build(unit: &CompilationUnitOwnership) -> Option<Arc<Self>> {
        let facts = &unit.borrow_results;
        if facts.terminal_map_splits.is_empty() {
            return None;
        }
        #[cfg(test)]
        tests::count(|w| w.builds += 1);
        let mut index = Self::default();
        for (i, split) in facts.terminal_map_splits.iter().enumerate() {
            #[cfg(test)]
            tests::count(|w| w.visits += 1);
            index.exits.entry(split.exit()).or_default().record(i);
            for (arm, key) in split.arms().into_iter().zip(split.keys) {
                let call = arm.call();
                index.origins.entry(call).or_default();
                index.forwarded.entry(call).or_default();
                index.loans.entry((call, arm.argument())).or_default();
                if let Some(id) = transient(key) {
                    index.loans.entry((call, id)).or_default();
                }
            }
        }
        fill(
            &mut index.origins,
            unit.borrow_return_origins.iter().map(|o| o.expression()),
        );
        fill(
            &mut index.forwarded,
            facts.forwarded.iter().map(|f| f.call()),
        );
        fill(
            &mut index.loans,
            unit.loans.iter().map(|l| (l.call(), l.argument())),
        );
        Some(Arc::new(index))
    }
}

impl CompilationUnitOwnership {
    pub(in crate::ownership_checking) fn exact_terminal_map_return(
        &self,
        exit: Id,
        root: UnitSymbolId,
        marker: Span,
    ) -> Option<&TerminalMapSplit<Id>> {
        let index = self.terminal_map_index.as_ref()?;
        let facts = &self.borrow_results;
        let split = row(&index.exits, exit, &facts.terminal_map_splits)?;
        if split.exit() != exit {
            return None;
        }
        for (arm, key) in split.arms().into_iter().zip(split.keys) {
            let call = arm.call();
            let origin = row(&index.origins, call, &self.borrow_return_origins)?;
            let forwarded = row(&index.forwarded, call, &facts.forwarded)?;
            let shared = |argument| {
                let loan = row(&index.loans, (call, argument), &self.loans)?;
                (loan.call() == call
                    && loan.argument() == argument
                    && loan.kind() == LoanKind::Shared)
                    .then_some(loan.target())
            };
            if origin.expression() != call
                || origin.declaration_span() != marker
                || !matches!(origin.origin(), UnitLoanTarget::Place(p)
                    if p.is_root() && p.root() == root && p.as_field_path().is_some())
                || forwarded != &arm
                || shared(arm.argument())? != origin.origin()
            {
                return None;
            }
            if let Some(id) = transient(key)
                && shared(id)? != &UnitLoanTarget::Temporary(id)
            {
                return None;
            }
        }
        Some(split)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ownership_checking::{UnitPreflightFacts, compilation_unit::formed_tests::Fixture};
    use std::{cell::Cell, fmt::Write};

    #[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) struct Work {
        pub(super) builds: usize,
        pub(super) visits: usize,
        pub(super) lookups: usize,
    }

    thread_local! {
        static WORK: Cell<Work> = Cell::new(Work::default());
    }
    pub(super) fn count(change: impl FnOnce(&mut Work)) {
        WORK.with(|cell| {
            let mut work = cell.get();
            change(&mut work);
            cell.set(work);
        });
    }

    fn fixture(n: usize) -> CompilationUnitOwnership {
        let mut text = String::from("class Row(val n: Int)\n");
        for i in 0..n {
            writeln!(text, "fun lookup{i}(borrow source: MutableMap<Int, Row>, first: Boolean): borrow Row from source {{ return if (first) source.requireValue(1) else source.requireValue(2) }}").unwrap();
        }
        let unit = Fixture::new(&[("batch.ko", &text)]).shared();
        assert_eq!(unit.borrow_results.terminal_map_splits.len(), n);
        unit
    }

    #[test]
    fn terminal_map_index_visits_rows_once_for_repeated_queries() {
        for n in [8, 16] {
            WORK.with(|cell| cell.set(Work::default()));
            let unit = fixture(n);
            let copy = unit.clone();
            assert!(Arc::ptr_eq(
                unit.terminal_map_index.as_ref().unwrap(),
                copy.terminal_map_index.as_ref().unwrap()
            ));
            let facts: &dyn UnitPreflightFacts = &unit;
            // Provider, subset and builder all consult this same Unit query.
            for _ in 0..3 {
                for (split, origins) in facts
                    .borrow_results()
                    .terminal_map_splits()
                    .iter()
                    .zip(facts.borrow_return_origins().chunks_exact(2))
                {
                    let UnitLoanTarget::Place(p) = origins[0].origin() else {
                        panic!("root")
                    };
                    let found = facts
                        .terminal_map_return(split.exit(), p.root(), origins[0].declaration_span())
                        .unwrap();
                    assert!(std::ptr::eq(found, split));
                }
            }
            // One split, two sources, two forwarded, four loans per function.
            assert_eq!(
                WORK.with(Cell::get),
                Work {
                    builds: 1,
                    visits: 9 * n,
                    lookups: 3 * 9 * n
                }
            );
        }
    }

    #[test]
    fn terminal_map_index_duplicate_call_key_is_ambiguous() {
        let mut unit = fixture(1);
        let split = unit.borrow_results.terminal_map_splits[0];
        let arm = split.arms()[0];
        let key = transient(split.keys[0]).unwrap();
        let extra = unit
            .loans
            .iter()
            .find(|l| l.call() == arm.call() && l.argument() == key)
            .unwrap()
            .clone();
        unit.loans.push(extra);
        unit.terminal_map_index = Index::build(&unit);
        let origin = &unit.borrow_return_origins[0];
        let UnitLoanTarget::Place(p) = origin.origin() else {
            panic!("root")
        };
        assert!(
            unit.terminal_map_return(split.exit(), p.root(), origin.declaration_span())
                .is_none()
        );
    }
}
