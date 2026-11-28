//! Observation of one actual committed conditional Continue; no published plan.
use super::*;

impl Transaction {
    pub(super) fn arm_continue(&mut self, checker: &Checker<'_>) {
        if let Some(jump) = self.armed.continue_jump {
            self.continue_watch = Some(Watch {
                jump: checker.unit_expression(jump),
                observed: None,
            });
        }
    }
}
pub(super) struct Watch {
    jump: UnitExpressionId,
    observed: Option<Result<(ValueState, [ActionHandle; 2]), &'static str>>,
}

pub(in super::super::super) struct Start {
    jump: UnitExpressionId,
    checkpoint: ActionHandle,
    active: bool,
    selected: bool,
}

fn committed_choice(txn: &Transaction, state: &ValueState) -> bool {
    let site = txn.armed.site;
    let ([Some(left), Some(right)], Some((holder, _, _))) = (&txn.arms, &txn.commit) else {
        return false;
    };
    left.roots == right.roots
        && left.closure == site.captures[0].lambda().expression()
        && right.closure == site.captures[1].lambda().expression()
        && left.asap
        && right.asap
        && value(state, site.holder) == Some(holder)
        && !state.closures.contains_key(&site.holder)
        && left
            .roots
            .iter()
            .all(|root| value(state, root.symbol) == Some(root))
}

fn live_provider(site: Site, state: &ValueState, active: bool) -> bool {
    matches!(state.iterations.as_slice(), [frame]
        if frame.matches_completed_continue_frame(site.provider, site.provider_source, active))
}

impl DropPlanner<'_, '_> {
    pub(in super::super::super) fn begin_selected_continue(
        &self,
        jump: UnitExpressionId,
        state: &ValueState,
    ) -> Option<Start> {
        let txn = self.selected_loop.as_ref()?;
        let watch = txn
            .continue_watch
            .as_ref()
            .filter(|watch| watch.jump == jump)?;
        let site = txn.armed.site;
        Some(Start {
            jump: watch.jump,
            checkpoint: self.iteration_actions.finite_cleanup_checkpoint(),
            active: live_provider(site, state, true),
            selected: committed_choice(txn, state),
        })
    }

    pub(in super::super::super) fn end_selected_continue(
        &mut self,
        state: &ValueState,
        start: Start,
    ) {
        let Some(txn) = self.selected_loop.as_mut() else {
            return;
        };
        let site = txn.armed.site;
        let post_selected = committed_choice(txn, state);
        let Some(watch) = txn
            .continue_watch
            .as_mut()
            .filter(|watch| watch.jump == start.jump)
        else {
            return;
        };
        let point = UnitDropPoint::ControlTransfer(start.jump);
        let end = self.iteration_actions.finite_cleanup_checkpoint();
        let rows = self
            .iteration_actions
            .exact_cleanup_cut::<2>([&start.checkpoint, &end], start.jump.source_unit());
        watch.observed = Some(if watch.observed.is_some() {
            Err("duplicate actual Continue")
        } else if !start.selected || !post_selected {
            Err("two committed roots and same holder")
        } else if !start.active || !live_provider(site, state, false) {
            Err("actual current-to-idle provider")
        } else if rows
            != Some([
                (
                    point,
                    Action::EndBinding {
                        statement: site.provider,
                        symbol: site.element,
                    },
                ),
                (point, Action::EndElement(site.provider)),
            ])
        {
            Err("exact ControlTransfer EndBinding then EndElement")
        } else {
            Ok((state.clone(), [start.checkpoint, end]))
        });
    }
}

impl DropPlanner<'_, '_> {
    pub(in super::super::super) fn seal_selected_continue(
        &mut self,
        provider: UnitStatementId,
        incoming: &ValueState,
    ) {
        if !self
            .selected_loop
            .as_ref()
            .is_some_and(|txn| txn.provider(provider) && txn.continue_watch.is_some())
        {
            return;
        }
        let mut txn = self.selected_loop.take().expect("matched transaction");
        let watch = txn
            .continue_watch
            .take()
            .expect("matched explicit Continue");
        self.completed_selected_loop = Some(match watch.observed {
            Some(Ok((completed, cut))) => self.seal_selected_provider(
                txn,
                provider,
                incoming,
                &completed,
                cut,
                Backedge::Continue(watch.jump),
            ),
            _ => Err(PlannerRejection::WrongCompletedState),
        });
    }
}
