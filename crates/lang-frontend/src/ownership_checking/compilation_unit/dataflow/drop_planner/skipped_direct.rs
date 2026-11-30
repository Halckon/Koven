//! Private proof of an actual implicit false edge, before its state is merged.
use super::*;
use crate::{
    ownership_checking::{
        UnitClosureCaptureSource, UnitDropPoint, UnitDropTarget,
        UnitIterationCleanupAction as Action,
    },
    type_checking::UnitExpressionId,
};

#[derive(Clone, Copy)]
pub(super) struct Outer {
    pub(super) statement: StatementId,
    pub(super) control: UnitExpressionId,
    pub(super) condition: UnitExpressionId,
    pub(super) flag: UnitSymbolId,
}

#[derive(Debug)]
pub(super) struct Skipped {
    pub(super) released: super::direct_replacement::Row,
    pub(super) terminal: [super::direct_replacement::Row; 3],
}

pub(super) struct Watch {
    pub(super) control: UnitExpressionId,
    pub(super) holder: UnitSymbolId,
    pub(super) original: UnitExpressionId,
    pub(super) roots: [UnitSymbolId; 2],
    pub(super) tail: StatementId,
    pub(super) call: UnitExpressionId,
    pub(super) result: Option<Result<Skipped, &'static str>>,
}

impl DropPlanner<'_, '_> {
    pub(super) fn observe_skipped_direct(
        &mut self,
        start: super::action_source::ActionHandle,
        skipped: &ValueState,
    ) {
        let Some(mut watch) = self.skipped_direct.take() else {
            return;
        };
        let result = if watch.result.is_some() {
            Err("duplicate false edge")
        } else {
            self.plan_skipped_direct(&watch, start, skipped)
        };
        watch.result = Some(result);
        self.skipped_direct = Some(watch);
    }

    fn plan_skipped_direct(
        &mut self,
        watch: &Watch,
        start: super::action_source::ActionHandle,
        skipped: &ValueState,
    ) -> Result<Skipped, &'static str> {
        let source = self.checker.source_unit;
        let [xs, ys] = watch.roots;
        if [watch.control, watch.original, watch.call]
            .iter()
            .any(|id| id.source_unit() != source)
            || [watch.holder, xs, ys]
                .iter()
                .any(|id| id.source_unit() != source)
            || !skipped.iterations.is_empty()
            || skipped.closures.get(&watch.holder) != Some(&watch.original.expression())
            || skipped.position(watch.holder).is_none()
            || skipped.position(xs).is_none()
            || skipped.position(ys).is_some()
        {
            return Err("false predecessor");
        }
        let end = self.iteration_actions.finite_cleanup_checkpoint();
        let [released] = self
            .iteration_actions
            .exact_cleanup_cut::<1>([&start, &end], source)
            .ok_or("false release coverage")?;
        let (point, Action::Drop(unused)) = &released else {
            return Err("false release kind");
        };
        if unused.point() != *point
            || unused.target() != UnitDropTarget::Named(ys)
            || unused.is_conditional_temporary()
            || *point
                != (UnitDropPoint::BranchExit {
                    control: watch.control,
                    branch: 1,
                })
        {
            return Err("false release identity");
        }
        let stream = self
            .plan_terminal_suffix(None, watch.tail, skipped.clone(), [watch.holder, xs, ys])
            .ok_or("no-frame terminal worker")?;
        let terminal = UnitDropPoint::CallReturn(watch.call);
        let [child, holder, root] = stream
            .exact_worker_cleanups::<3>(source)
            .ok_or("false terminal coverage")?;
        let drop = |row: &super::direct_replacement::Row, symbol| {
            matches!(row, (at, Action::Drop(fact))
            if *at == terminal && fact.point() == terminal && fact.target() == UnitDropTarget::Named(symbol))
        };
        if child
            != (
                terminal,
                Action::EndCaptureLoan {
                    closure: watch.original,
                    source: UnitClosureCaptureSource::Symbol(xs),
                },
            )
            || !drop(&holder, watch.holder)
            || !drop(&root, xs)
        {
            return Err("false terminal identity");
        }
        Ok(Skipped {
            released,
            terminal: [child, holder, root],
        })
    }
}
