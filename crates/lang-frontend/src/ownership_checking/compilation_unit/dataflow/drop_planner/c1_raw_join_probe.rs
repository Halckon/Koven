//! Private observation of actual C1 owner states before recovery discards them.
use super::*;
use crate::source::SourceId;
use std::cell::RefCell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    BeforeNullSettle,
    BeforeMerge,
    AfterMerge,
    Finished,
}

#[derive(Debug)]
pub(super) struct Row {
    pub(super) control: Option<UnitExpressionId>,
    pub(super) phase: Phase,
    pub(super) outcomes: Option<(bool, bool)>,
    pub(super) owners: Vec<Option<OwnedValue>>,
    pub(super) drops: Vec<UnitDropFact>,
    pub(super) deferred: Vec<UnitOwnershipDeferredFact>,
}

struct Trace {
    source: SourceId,
    root: UnitSymbolId,
    controls: [UnitExpressionId; 2],
    rows: Vec<Row>,
}
thread_local! {
    static ACTIVE: RefCell<Option<Trace>> = const { RefCell::new(None) };
}

struct Scope;
impl Drop for Scope {
    fn drop(&mut self) {
        ACTIVE.with(|slot| {
            let _ = slot.take();
        });
    }
}

pub(super) fn observe<T>(
    source: SourceId,
    root: UnitSymbolId,
    controls: [UnitExpressionId; 2],
    run: impl FnOnce() -> T,
) -> (T, Vec<Row>) {
    ACTIVE.with(|slot| {
        assert!(slot.borrow().is_none());
        assert!(
            slot.replace(Some(Trace {
                source,
                root,
                controls,
                rows: Vec::new(),
            }))
            .is_none()
        );
    });
    let _scope = Scope;
    let result = run();
    let rows = ACTIVE.with(|slot| slot.take().unwrap().rows);
    (result, rows)
}

fn capture(
    planner: &DropPlanner<'_, '_>,
    control: Option<UnitExpressionId>,
    phase: Phase,
    outcomes: Option<(bool, bool)>,
    states: &[ValueState],
) {
    ACTIVE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(trace) = slot.as_mut() else {
            return;
        };
        if planner.checker.source_unit != trace.root.source_unit()
            || planner.checker.parsed.source_id() != trace.source
            || control.is_some_and(|id| !trace.controls.contains(&id))
        {
            return;
        }
        let owners = states
            .iter()
            .map(|state| state.position(trace.root).map(|i| state.values[i].clone()))
            .collect();
        let drops = planner
            .facts
            .iter()
            .map(|row| row.into_unit(planner.checker.source_unit))
            .filter(|row| {
                row.target() == crate::ownership_checking::UnitDropTarget::Named(trace.root)
            })
            .collect();
        trace.rows.push(Row {
            control,
            phase,
            outcomes,
            owners,
            drops,
            deferred: planner.resource_deferred.clone(),
        });
    });
}

pub(super) fn branch(
    planner: &DropPlanner<'_, '_>,
    control: ExpressionId,
    phase: Phase,
    outcomes: (bool, bool),
    states: &[ValueState],
) {
    capture(
        planner,
        Some(planner.checker.unit_expression(control)),
        phase,
        Some(outcomes),
        states,
    );
}
pub(super) fn finish(planner: &DropPlanner<'_, '_>) {
    capture(planner, None, Phase::Finished, None, &[]);
}
