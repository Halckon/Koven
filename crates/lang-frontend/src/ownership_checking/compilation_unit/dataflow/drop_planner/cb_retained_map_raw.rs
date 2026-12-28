//! Test-only observations of the original retained Map callback planner.
use super::*;
use crate::{
    ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action, UnitLoanFact,
        UnitReceiverCallReturnEndFact, UnitReceiverOwnershipFact,
    },
    source::SourceId,
};
use std::cell::RefCell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    BeforeMerge,
    AfterMerge,
    BeforeReturn,
    AfterReturn,
    Finished,
}

#[derive(Debug)]
pub(super) struct State {
    pub(super) owners: Vec<Option<OwnedValue>>,
    pub(super) closures: Vec<Option<UnitExpressionId>>,
    pub(super) pending: Vec<UnitLoanFact>,
    pub(super) pending_receivers: Vec<UnitReceiverOwnershipFact>,
}

#[derive(Debug)]
pub(super) struct Row {
    pub(super) phase: Phase,
    pub(super) expression: Option<UnitExpressionId>,
    pub(super) states: Vec<State>,
    pub(super) live_after: Vec<UnitSymbolId>,
    pub(super) drops: Vec<UnitDropFact>,
    pub(super) actions: Vec<(UnitDropPoint, Action)>,
    pub(super) receiver_return_ends: Vec<UnitReceiverCallReturnEndFact>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DrainPath {
    Direct,
    General,
}

#[derive(Debug)]
pub(super) struct Drain {
    pub(super) call: UnitExpressionId,
    pub(super) path: DrainPath,
    pub(super) action: Action,
}
#[derive(Debug)]
pub(super) struct OwnerSnapshot {
    pub(super) owners: [Option<OwnedValue>; 5],
    pub(super) closures: [Option<UnitExpressionId>; 5],
    pub(super) closure_asap: [Option<bool>; 5],
}
#[derive(Debug)]
pub(super) enum IdentityEvent {
    BeforeSplit {
        statement: StatementId,
        state: OwnerSnapshot,
    },
    BranchEntry {
        branch: usize,
        facts: Vec<UnitDropFact>,
    },
    ArmStart(usize),
    Taken {
        branch: usize,
        expression: UnitExpressionId,
        value: Option<OwnedValue>,
    },
    ArmEnd(usize),
    SelectedInserted {
        statement: StatementId,
        symbol: UnitSymbolId,
        state: OwnerSnapshot,
    },
}
struct Trace {
    source: SourceId,
    symbols: [UnitSymbolId; 5],
    split: UnitExpressionId,
    split_statement: StatementId,
    calls: [UnitExpressionId; 3],
    rows: Vec<Row>,
    drains: Vec<Drain>,
    identities: Vec<IdentityEvent>,
    active_arm: Option<usize>,
}
thread_local! {
    static ACTIVE: RefCell<Option<Trace>> = const { RefCell::new(None) };
}

pub(super) fn observe<T>(
    source: SourceId,
    symbols: [UnitSymbolId; 5],
    split: UnitExpressionId,
    split_statement: StatementId,
    calls: [UnitExpressionId; 3],
    run: impl FnOnce() -> T,
) -> (T, Vec<Row>, Vec<Drain>, Vec<IdentityEvent>) {
    assert!(ACTIVE.with(|slot| {
        slot.replace(Some(Trace {
            source,
            symbols,
            split,
            split_statement,
            calls,
            rows: Vec::new(),
            drains: Vec::new(),
            identities: Vec::new(),
            active_arm: None,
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
    let result = run();
    let trace = ACTIVE.with(|slot| slot.take().unwrap());
    (result, trace.rows, trace.drains, trace.identities)
}

// Observe actual planner-owned identities before either branch can consume
// them; this is test-only and has no effect on ordinary owner tracking.
fn owner_snapshot(
    planner: &DropPlanner<'_, '_>,
    trace: &Trace,
    state: &ValueState,
) -> OwnerSnapshot {
    OwnerSnapshot {
        owners: trace
            .symbols
            .map(|symbol| state.position(symbol).map(|i| state.values[i].clone())),
        closures: trace.symbols.map(|symbol| {
            state
                .closures
                .get(&symbol)
                .map(|id| planner.checker.unit_expression(*id))
        }),
        closure_asap: trace
            .symbols
            .map(|symbol| state.closure_asap.get(&symbol).copied()),
    }
}

fn identity(planner: &DropPlanner<'_, '_>, record: impl FnOnce(&mut Trace)) {
    ACTIVE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(trace) = slot.as_mut() else { return };
        if planner.checker.parsed.source_id() == trace.source
            && planner.checker.source_unit == trace.split.source_unit()
        {
            record(trace);
        }
    });
}

pub(super) fn before_split(
    planner: &DropPlanner<'_, '_>,
    statement: StatementId,
    state: &ValueState,
) {
    identity(planner, |trace| {
        if statement == trace.split_statement {
            let state = owner_snapshot(planner, trace, state);
            trace
                .identities
                .push(IdentityEvent::BeforeSplit { statement, state });
        }
    });
}

pub(super) fn branch_entry(
    planner: &DropPlanner<'_, '_>,
    split: ExpressionId,
    branch: usize,
    first_fact: usize,
) {
    identity(planner, |trace| {
        if planner.checker.unit_expression(split) == trace.split {
            let facts = planner.facts[first_fact..]
                .iter()
                .map(|row| row.into_unit(planner.checker.source_unit))
                .collect();
            trace
                .identities
                .push(IdentityEvent::BranchEntry { branch, facts });
        }
    });
}

pub(super) fn arm_start(planner: &DropPlanner<'_, '_>, split: ExpressionId, branch: usize) {
    identity(planner, |trace| {
        if planner.checker.unit_expression(split) == trace.split {
            assert!(trace.active_arm.replace(branch).is_none());
            trace.identities.push(IdentityEvent::ArmStart(branch));
        }
    });
}

pub(super) fn take(
    planner: &DropPlanner<'_, '_>,
    expression: ExpressionId,
    value: Option<&OwnedValue>,
) {
    identity(planner, |trace| {
        if let Some(branch) = trace.active_arm {
            trace.identities.push(IdentityEvent::Taken {
                branch,
                expression: planner.checker.unit_expression(expression),
                value: value.cloned(),
            });
        }
    });
}

pub(super) fn arm_end(planner: &DropPlanner<'_, '_>, split: ExpressionId, branch: usize) {
    identity(planner, |trace| {
        if planner.checker.unit_expression(split) == trace.split {
            assert_eq!(trace.active_arm.take(), Some(branch));
            trace.identities.push(IdentityEvent::ArmEnd(branch));
        }
    });
}

pub(super) fn selected_inserted(
    planner: &DropPlanner<'_, '_>,
    statement: StatementId,
    symbol: UnitSymbolId,
    state: &ValueState,
) {
    identity(planner, |trace| {
        if statement == trace.split_statement {
            let state = owner_snapshot(planner, trace, state);
            trace.identities.push(IdentityEvent::SelectedInserted {
                statement,
                symbol,
                state,
            });
        }
    });
}

fn capture(
    planner: &DropPlanner<'_, '_>,
    phase: Phase,
    expression: Option<UnitExpressionId>,
    states: &[ValueState],
) {
    ACTIVE.with(|slot|{
        let mut slot=slot.borrow_mut();
        let Some(trace)=slot.as_mut() else{return};
        if planner.checker.parsed.source_id()!=trace.source || planner.checker.source_unit!=trace.split.source_unit() ||
            match phase {
                Phase::BeforeMerge | Phase::AfterMerge => expression != Some(trace.split),
                Phase::BeforeReturn | Phase::AfterReturn => !expression.is_some_and(|id|trace.calls.contains(&id)),
                Phase::Finished => expression.is_some(),
            } { return; }
        let states=states.iter().map(|state| State {
            owners:trace.symbols.iter().map(|&symbol| state.position(symbol).map(|i| state.values[i].clone())).collect(),
            closures:trace.symbols.iter().map(|symbol|state.closures.get(symbol).map(|id|planner.checker.unit_expression(*id))).collect(),
            pending:state.pending_loans.iter().filter_map(|pending|match &pending.0 {
                Action::EndCallLoan(loan) if trace.calls.contains(&loan.call()) =>Some(loan.clone()), _=>None
            }).collect(),
            pending_receivers:state.pending_loans.iter().filter_map(|pending|match &pending.0 {
                Action::EndReceiverLoan(receiver) if trace.calls.contains(&receiver.call()) =>Some(receiver.clone()), _=>None
            }).collect(),
        }).collect();
        let live_after=expression.map_or_else(Vec::new,|id|trace.symbols.iter().copied().filter(|root|planner.liveness.expression_after[id.expression().index()].contains(root)).collect());
        let drops=planner.facts.iter().map(|row|row.into_unit(planner.checker.source_unit)).filter(|row|matches!(row.target(),UnitDropTarget::Named(symbol) if trace.symbols.contains(&symbol))).collect();
        let actions=planner.iteration_actions.iter().filter_map(|(point,action)| {
            match action {
                Action::EndCallLoan(loan) if trace.calls.contains(&loan.call())=>Some((point.into_unit(planner.checker.source_unit),action.clone())),
                _=>None,
            }
        }).collect();
        let receiver_return_ends=planner.iteration_actions.receiver_return_ends()
            .into_iter().filter(|end|trace.calls.contains(&end.receiver().call())).collect();
        trace.rows.push(Row{phase,expression,states,live_after,drops,actions,receiver_return_ends});
    });
}

/// Observe the token at the actual normal-return removal site, not by
/// comparing the pending state before and after or by reading an end span.
pub(super) fn drain(
    planner: &DropPlanner<'_, '_>,
    call: UnitExpressionId,
    path: DrainPath,
    action: &Action,
) {
    ACTIVE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(trace) = slot.as_mut() else { return };
        if planner.checker.parsed.source_id() != trace.source
            || planner.checker.source_unit != call.source_unit()
            || !trace.calls.contains(&call)
        {
            return;
        }
        match action {
            Action::EndCallLoan(loan) if loan.call() == call => (),
            Action::EndReceiverLoan(receiver) if receiver.call() == call => (),
            _ => return,
        }
        trace.drains.push(Drain {
            call,
            path,
            action: action.clone(),
        });
    });
}

pub(super) fn branch(
    planner: &DropPlanner<'_, '_>,
    id: ExpressionId,
    states: &[ValueState],
    after: bool,
) {
    capture(
        planner,
        if after {
            Phase::AfterMerge
        } else {
            Phase::BeforeMerge
        },
        Some(planner.checker.unit_expression(id)),
        states,
    );
}
pub(super) fn call(
    planner: &DropPlanner<'_, '_>,
    id: ExpressionId,
    state: &ValueState,
    after: bool,
) {
    capture(
        planner,
        if after {
            Phase::AfterReturn
        } else {
            Phase::BeforeReturn
        },
        Some(planner.checker.unit_expression(id)),
        std::slice::from_ref(state),
    );
}
pub(super) fn finish(planner: &DropPlanner<'_, '_>) {
    capture(planner, Phase::Finished, None, &[]);
}
