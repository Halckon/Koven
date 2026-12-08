//! Whole-Unit join of authentic checker observations before the fail-closed gate.
use std::collections::BTreeMap;

use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::{
        UnitDropPoint, UnitLoanTarget,
        borrow_result::{BorrowResultFacts, IndexedBorrowContinuity},
    },
    type_checking::UnitExpressionId,
};

type Facts = BorrowResultFacts<UnitExpressionId, UnitSymbolId, UnitLoanTarget, UnitDropPoint>;
type Continuity = IndexedBorrowContinuity<UnitExpressionId, UnitSymbolId, UnitDropPoint>;
type IsolatedBindingEnd =
    crate::ownership_checking::borrow_result::BorrowBindingEndFact<UnitSymbolId, UnitDropPoint>;

fn unique<K: Ord, V>(index: &mut BTreeMap<K, Option<V>>, key: K, value: V) {
    index
        .entry(key)
        .and_modify(|row| *row = None)
        .or_insert(Some(value));
}

pub(super) fn collect(facts: &Facts) -> Vec<Continuity> {
    collect_with_ends(facts, std::iter::empty())
}

pub(super) fn collect_with_ends<'a>(
    facts: &'a Facts,
    isolated: impl IntoIterator<Item = &'a IsolatedBindingEnd>,
) -> Vec<Continuity> {
    if facts.indexed_return_traces.is_empty() || facts.indexed_binding_traces.is_empty() {
        return Vec::new();
    }
    let (mut producers, mut calls, mut results, mut ends) = (
        BTreeMap::new(),
        BTreeMap::new(),
        BTreeMap::new(),
        BTreeMap::new(),
    );
    for producer in &facts.indexed_return_traces {
        unique(&mut producers, producer.declaration, producer);
    }
    for caller in &facts.indexed_binding_traces {
        unique(&mut calls, caller.source.call(), caller);
        unique(&mut results, caller.binding, ());
    }
    for end in facts.ends.iter().chain(isolated) {
        unique(&mut ends, end.binding(), end);
    }
    calls
        .into_iter()
        .filter_map(|(call, caller)| {
            let caller = caller?;
            let unit = caller.caller.source_unit();
            let producer = *producers.get(&caller.callee)?.as_ref()?;
            let end = *ends.get(&caller.binding)?.as_ref()?;
            if results.get(&caller.binding) != Some(&Some(()))
                || call.source_unit() != unit
                || caller.binding.source_unit() != unit
                || caller.initializer.source_unit() != unit
                || !matches!(end.point(), UnitDropPoint::AfterStatement(end)
                if end.source_unit() == unit)
            {
                return None;
            }
            Some(Continuity {
                caller: caller.caller,
                call,
                producer: *producer,
                end: *end,
            })
        })
        .collect()
}
