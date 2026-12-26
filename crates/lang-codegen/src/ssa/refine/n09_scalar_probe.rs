//! Test-only observations of the actual admitted N09 caller.
use super::{CallableRoute, RefineInputs};
use lang_frontend::{
    ast::StatementId,
    name_resolution::{SourceUnitId, UnitSymbolId},
    ownership_checking::{BorrowBindingFact, UnitDropPoint, UnitLoanTarget, UnitPreflightFacts},
    parser::ParsedFile,
    source::{SourceMap, Span},
    type_checking::UnitExpressionId,
};
use std::{cell::RefCell, collections::BTreeSet};

type BindingFact = BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>;

#[derive(Debug)]
pub(in crate::ssa) struct BindingCheck {
    pub(in crate::ssa) fact: BindingFact,
    pub(in crate::ssa) ends: Vec<UnitDropPoint>,
    pub(in crate::ssa) allowed: Option<Vec<usize>>,
    pub(in crate::ssa) scope: Option<StatementId>,
}

type GateRow = ((bool, bool, bool), [Option<bool>; 4]);
#[derive(Debug, Default)]
pub(in crate::ssa) struct Rows {
    pub(in crate::ssa) bindings: Vec<BindingCheck>,
    pub(in crate::ssa) entry: Vec<bool>,
    pub(in crate::ssa) subset: Vec<GateRow>,
    pub(in crate::ssa) route: Vec<&'static str>,
}
struct Capture {
    span: Span,
    source_unit: SourceUnitId,
    source: &'static str,
    binding: UnitSymbolId,
    initializer: UnitExpressionId,
    rows: Rows,
}
thread_local! {
    static ACTIVE: RefCell<Option<Capture>> = const { RefCell::new(None) };
}

fn record(sources: &SourceMap, span: Span, source_unit: SourceUnitId, f: impl FnOnce(&mut Rows)) {
    ACTIVE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(capture) = slot.as_mut()
            && span == capture.span
            && source_unit == capture.source_unit
            && sources.source_text(span.source_id()) == Ok(capture.source)
        {
            f(&mut capture.rows);
        }
    });
}

// Called just before the reached whole-function binding frontier. The
// authoritative ends are the checked binding facts, not inferred owner drops.
pub(in crate::ssa) fn binding(
    file: &ParsedFile,
    fact: &BindingFact,
    owned: &dyn UnitPreflightFacts,
    scope: Option<StatementId>,
    allowed: Option<&BTreeSet<usize>>,
) {
    ACTIVE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(capture) = slot.as_mut()
            && file.source_id() == capture.span.source_id()
            && fact.binding() == capture.binding
            && fact.initializer() == capture.initializer
            && fact.marker_span().source_id() == capture.span.source_id()
            && capture.span.start() <= fact.marker_span().start()
            && fact.marker_span().end() <= capture.span.end()
        {
            capture.rows.bindings.push(BindingCheck {
                fact: fact.clone(),
                ends: owned
                    .borrow_results()
                    .ends()
                    .iter()
                    .filter(|end| end.binding() == fact.binding())
                    .map(|end| end.point())
                    .collect(),
                allowed: allowed.map(|ids| ids.iter().copied().collect()),
                scope,
            });
        }
    });
}

pub(in crate::ssa) fn entry(sources: &SourceMap, span: Span, unit: SourceUnitId, allowed: bool) {
    record(sources, span, unit, |rows| rows.entry.push(allowed));
}
pub(in crate::ssa) fn subset(
    inputs: &RefineInputs<'_>,
    gate: (bool, bool, bool),
    visited: [Option<bool>; 4],
) {
    record(inputs.sources, inputs.span, inputs.source_unit, |rows| {
        rows.subset.push((gate, visited))
    });
}
pub(in crate::ssa) fn route(inputs: &RefineInputs<'_>, route: &CallableRoute) {
    let name = match route {
        CallableRoute::Refine => "refine",
        CallableRoute::Compatibility => "compatibility",
        CallableRoute::OwnedNested(_) => "owned-nested",
        CallableRoute::ForcedPerFamily => "forced-per-family",
    };
    record(inputs.sources, inputs.span, inputs.source_unit, |rows| {
        rows.route.push(name)
    });
}
pub(in crate::ssa) fn observe<T>(
    span: Span,
    source_unit: SourceUnitId,
    source: &'static str,
    binding: UnitSymbolId,
    initializer: UnitExpressionId,
    lower: impl FnOnce() -> T,
) -> (T, Rows) {
    assert!(ACTIVE.with(|slot| {
        slot.replace(Some(Capture {
            span,
            source_unit,
            source,
            binding,
            initializer,
            rows: Rows::default(),
        }))
        .is_none()
    }));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ACTIVE.with(|slot| {
                let _ = slot.take();
            });
        }
    }
    let _reset = Reset;
    let result = lower();
    let rows = ACTIVE.with(|slot| slot.take().unwrap().rows);
    (result, rows)
}
