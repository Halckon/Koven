//! Private evidence of the actual loop Break and its distinct terminal path.
use super::*;
use crate::{
    ownership_checking::{
        UnitClosureCaptureSource, UnitDropPoint, UnitDropTarget,
        UnitIterationCleanupAction as Action,
    },
    type_checking::UnitExpressionId,
};

pub(super) struct Watch {
    pub(super) jump: UnitExpressionId,
    pub(super) provider: UnitStatementId,
    pub(super) flags: UnitSymbolId,
    pub(super) holder: UnitSymbolId,
    pub(super) roots: [UnitSymbolId; 2],
    pub(super) forms: [UnitExpressionId; 2],
    pub(super) tail: StatementId,
    pub(super) terminal: UnitExpressionId,
    pub(super) zero: bool,
    pub(super) start: Option<super::action_source::ActionHandle>,
    pub(super) result: Option<Result<Receipt, &'static str>>,
}

pub(super) struct Start {
    at: super::action_source::ActionHandle,
    incoming: bool,
}

#[derive(Debug)]
pub(super) struct Receipt {
    pub(super) teardown: [super::direct_replacement::Row; 3],
    pub(super) terminal: [super::direct_replacement::Row; 3],
}

impl DropPlanner<'_, '_> {
    fn matches_holder(&self, watch: &Watch, state: &ValueState, selected: usize) -> bool {
        let roots = watch.roots.map(|symbol| state.position(symbol).is_some());
        roots == [selected == 0, true]
            && state.position(watch.holder).is_some()
            && state.closures.get(&watch.holder) == Some(&watch.forms[selected].expression())
            && self.has_live_shared_capture(state, watch.roots[selected])
    }

    pub(super) fn begin_completed_break(
        &self,
        jump: UnitExpressionId,
        state: &ValueState,
    ) -> Option<Start> {
        let watch = self
            .completed_break
            .as_ref()
            .filter(|watch| watch.jump == jump)?;
        Some(Start {
            at: self.iteration_actions.finite_cleanup_checkpoint(),
            incoming: self.matches_holder(watch, state, 1)
                && matches!(state.iterations.as_slice(), [frame]
                    if frame.matches_completed_continue_frame(watch.provider, watch.flags, true)),
        })
    }

    pub(super) fn observe_break_zero(&mut self, provider: UnitStatementId, state: &ValueState) {
        let Some(mut watch) = self.completed_break.take() else {
            return;
        };
        if watch.provider == provider {
            watch.zero = self.matches_holder(&watch, state, 0)
                && matches!(state.iterations.as_slice(), [frame]
                    if frame.matches_completed_continue_frame(provider, watch.flags, false));
        }
        self.completed_break = Some(watch);
    }

    pub(super) fn end_completed_break(&mut self, state: &ValueState, start: Start) {
        let Some(mut watch) = self.completed_break.take() else {
            return;
        };
        let checkpoint = start.at.clone();
        let checked = if watch.result.is_some() {
            Err("duplicate Break")
        } else {
            self.seal_break_terminal(&watch, state, start)
        };
        watch.start = checked.is_ok().then_some(checkpoint);
        watch.result = Some(checked);
        self.completed_break = Some(watch);
    }

    fn seal_break_terminal(
        &mut self,
        watch: &Watch,
        state: &ValueState,
        start: Start,
    ) -> Result<Receipt, &'static str> {
        if !start.incoming || !state.iterations.is_empty() || !self.matches_holder(watch, state, 1)
        {
            return Err("actual Break predecessor/provider");
        }
        let point = UnitDropPoint::ControlTransfer(watch.jump);
        let stop = self.iteration_actions.finite_cleanup_checkpoint();
        let teardown = self
            .iteration_actions
            .exact_cleanup_cut::<3>([&start.at, &stop], watch.jump.source_unit())
            .filter(|rows| {
                rows == &[
                    (point, Action::EndElement(watch.provider)),
                    (point, Action::FinishProvider(watch.provider)),
                    (point, Action::EndSource(watch.provider)),
                ]
            })
            .ok_or("actual Break teardown")?;
        let [xs, ys] = watch.roots;
        // The original next statement, reached from the actual post-Break
        // state with no provider frame. Do not evaluate the loop body again.
        let terminal = self
            .plan_terminal_suffix(None, watch.tail, state.clone(), [watch.holder, xs, ys])
            .and_then(|out| out.exact_worker_cleanups::<3>(watch.jump.source_unit()))
            .ok_or("actual Break terminal worker")?;
        let point = UnitDropPoint::CallReturn(watch.terminal);
        let drop = |row: &super::direct_replacement::Row, symbol| {
            matches!(row, (at, Action::Drop(fact)) if *at == point && fact.point() == point
                && fact.target() == UnitDropTarget::Named(symbol) && !fact.is_conditional_temporary()
                && state.position(symbol).is_some_and(|i| state.values[i].origin == fact.value_origin()))
        };
        if terminal[0]
            != (
                point,
                Action::EndCaptureLoan {
                    closure: watch.forms[1],
                    source: UnitClosureCaptureSource::Symbol(ys),
                },
            )
            || !drop(&terminal[1], watch.holder)
            || !drop(&terminal[2], ys)
        {
            return Err("actual Break terminal ys holder and root");
        }
        Ok(Receipt { teardown, terminal })
    }
}
