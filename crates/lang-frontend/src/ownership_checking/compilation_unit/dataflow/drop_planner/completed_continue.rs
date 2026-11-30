//! Validate the actual Continue cleanup and its live selected predecessor.
use super::*;
use crate::{
    ownership_checking::{UnitDropPoint, UnitIterationCleanupAction as Row},
    type_checking::UnitExpressionId,
};

pub(super) struct Watch {
    pub(super) jump: UnitExpressionId,
    pub(super) provider: UnitStatementId,
    pub(super) flags: UnitSymbolId,
    pub(super) holder: UnitSymbolId,
    pub(super) roots: [UnitSymbolId; 2],
    pub(super) fresh: UnitExpressionId,
    pub(super) observed: Option<Result<(), &'static str>>,
    pub(super) continued: Option<(
        super::action_source::ActionHandle,
        ValueState,
        super::direct_replacement::Row,
    )>,
}

pub(super) struct Start {
    actions: super::action_source::ActionHandle,
    selected: bool,
    provider: bool,
}

impl DropPlanner<'_, '_> {
    fn selected_jump_holder(&self, watch: &Watch, state: &ValueState) -> bool {
        let [xs, ys] = watch.roots;
        state.position(watch.holder).is_some()
            && state.position(xs).is_none()
            && state.position(ys).is_some()
            && state.closures.get(&watch.holder) == Some(&watch.fresh.expression())
            && self.has_live_shared_capture(state, ys)
    }

    pub(super) fn begin_completed_continue(
        &self,
        jump: UnitExpressionId,
        state: &ValueState,
    ) -> Option<Start> {
        let watch = self
            .completed_continue
            .as_ref()
            .filter(|watch| watch.jump == jump)?;
        Some(Start {
            actions: self.iteration_actions.finite_cleanup_checkpoint(),
            selected: self.selected_jump_holder(watch, state),
            provider: matches!(state.iterations.as_slice(), [frame]
                if frame.matches_completed_continue_frame(watch.provider, watch.flags, true)),
        })
    }

    pub(super) fn end_completed_continue(&mut self, state: &ValueState, start: Start) {
        let Some(mut watch) = self.completed_continue.take() else {
            return;
        };
        let point = UnitDropPoint::ControlTransfer(watch.jump);
        let stop = self.iteration_actions.finite_cleanup_checkpoint();
        let cleanup = self
            .iteration_actions
            .exact_cleanup_cut::<1>([&start.actions, &stop], watch.jump.source_unit())
            .filter(|[row]| row == &(point, Row::EndElement(watch.provider)));
        let after = matches!(state.iterations.as_slice(), [frame]
            if frame.matches_completed_continue_frame(watch.provider, watch.flags, false));
        watch.observed = Some(if watch.observed.is_some() {
            Err("duplicate actual jump")
        } else if !start.selected {
            Err("old xs/new ys before transfer")
        } else if !start.provider {
            Err("actual active incoming frame")
        } else if cleanup.is_none() {
            Err("actual jump cleanup rows")
        } else if !after {
            Err("actual outgoing provider frame")
        } else if !self.selected_jump_holder(&watch, state) {
            Err("actual outgoing ys holder")
        } else {
            Ok(())
        });
        watch.continued = match (watch.observed, cleanup) {
            (Some(Ok(())), Some([element_end])) => {
                Some((start.actions, state.clone(), element_end))
            }
            _ => None,
        };
        self.completed_continue = Some(watch);
    }
}
