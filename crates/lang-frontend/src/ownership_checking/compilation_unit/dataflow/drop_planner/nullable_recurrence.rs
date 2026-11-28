//! Original assignment, normal predecessor, and carried-exhaustion action cuts.
use super::*;
use crate::ownership_checking::{
    UnitDropFact, UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
    UnitIterationExitKind, UnitLoanTarget,
};

#[derive(Clone, Copy)]
struct Site {
    provider: UnitStatementId,
    binding: UnitSymbolId,
    saved: UnitSymbolId,
    current: UnitSymbolId,
    formation: UnitExpressionId,
    writes: [UnitExpressionId; 2],
}

/// The only observed retirement here is the actual initial root row.
struct Overwrite {
    write: UnitExpressionId,
    rhs: UnitExpressionId,
    seed: UnitDropFact,
}

struct Terminal {
    actions: action_source::ActionSource,
    start: action_source::ActionHandle,
    end: action_source::ActionHandle,
}

impl Terminal {
    fn resolve(&self, provider: UnitStatementId) -> Option<[(UnitDropPoint, Action); 4]> {
        self.actions
            .exact_cleanup_cut([&self.start, &self.end], provider.source_unit())
    }
}

struct Predecessor {
    site: Site,
    commits: [bool; 2],
    cleanup: [(UnitDropPoint, Action); 2],
    carried_exit: Box<Terminal>,
    overwrite: Overwrite,
}

pub(in crate::ownership_checking::compilation_unit::dataflow) struct Watch {
    site: Site,
    commits: [Option<bool>; 2],
    cleanup: Option<[(UnitDropPoint, Action); 2]>,
    carried_exit: Option<Box<Terminal>>,
    overwrite: Option<Overwrite>,
}

impl Watch {
    fn consume(self) -> Option<Predecessor> {
        let [publish, take] = self.commits;
        Some(Predecessor {
            site: self.site,
            commits: [publish?, take?],
            cleanup: self.cleanup?,
            carried_exit: self.carried_exit?,
            overwrite: self.overwrite?,
        })
    }
}

impl DropPlanner<'_, '_> {
    pub(super) fn observe_nullable_commit(
        &mut self,
        write: UnitExpressionId,
        rhs: UnitExpressionId,
        holder: UnitSymbolId,
        retired_prior: bool,
        state: &ValueState,
    ) {
        let Some(watch) = &mut self.nullable_recurrence else {
            return;
        };
        let site = &watch.site;
        let Some(arm) = site.writes.iter().position(|selected| *selected == write) else {
            return;
        };
        let valid = watch.commits[arm].is_none()
            && holder == site.saved
            && retired_prior == (arm == 0)
            && state
                .iterations
                .last()
                .is_some_and(|frame| frame.nullable_seed_active(site.provider))
            && self
                .checker
                .typed
                .assignment(write)
                .is_some_and(|typed| typed.value() == rhs && typed.falls_through())
            && self
                .checker
                .parsed
                .ast()
                .expressions()
                .get(rhs.expression())
                .ok()
                .and_then(|node| self.checker.reference_symbol(node.span()))
                == Some(site.current)
            && state.position(site.current).is_none()
            && state.position(holder).is_some()
            && state.closures.get(&holder) == Some(&site.formation.expression());
        watch.commits[arm] = Some(valid);
    }

    pub(super) fn nullable_overwrite_checkpoint(
        &self,
        write: UnitExpressionId,
    ) -> Option<action_source::ActionHandle> {
        let watch = self.nullable_recurrence.as_ref()?;
        (watch.site.writes[0] == write && watch.commits[0] == Some(true))
            .then(|| self.iteration_actions.finite_cleanup_checkpoint())
    }

    pub(super) fn observe_nullable_overwrite(
        &mut self,
        write: UnitExpressionId,
        rhs: UnitExpressionId,
        start: action_source::ActionHandle,
    ) {
        let watch = self.nullable_recurrence.as_mut().unwrap();
        if watch.overwrite.is_some() {
            return;
        }
        let end = self.iteration_actions.finite_cleanup_checkpoint();
        let Some([(point, Action::Drop(seed))]) = self
            .iteration_actions
            .exact_cleanup_cut([&start, &end], write.source_unit())
        else {
            return;
        };
        if point != UnitDropPoint::AfterExpression(rhs)
            || seed.point() != point
            || seed.target() != UnitDropTarget::Named(watch.site.saved)
            || seed.is_conditional_temporary()
        {
            return;
        }
        watch.overwrite = Some(Overwrite { write, rhs, seed });
    }

    pub(super) fn nullable_recurrence_checkpoint(
        &self,
        provider: UnitStatementId,
    ) -> Option<action_source::ActionHandle> {
        (self.nullable_recurrence.as_ref()?.site.provider == provider)
            .then(|| self.iteration_actions.finite_cleanup_checkpoint())
    }

    pub(super) fn observe_nullable_provider(
        &mut self,
        provider: UnitStatementId,
        start: action_source::ActionHandle,
        seed: &ValueState,
        complete: &ValueState,
    ) {
        let watch = self.nullable_recurrence.as_mut().unwrap();
        let Some(template) = self.checker.iterations.get(&provider) else {
            return;
        };
        let Some(UnitLoanTarget::Place(place)) = template.source() else {
            return;
        };
        let idle = |state: &ValueState| {
            state
                .iterations
                .last()
                .is_some_and(|frame| frame.nullable_seed_idle(provider, place.root()))
        };
        if !place.is_root()
            || !idle(seed)
            || !idle(complete)
            || seed.position(watch.site.saved).is_none()
            || complete.position(watch.site.saved).is_none()
            || complete.position(watch.site.current).is_some()
        {
            return;
        }
        let end = self.iteration_actions.finite_cleanup_checkpoint();
        let Some(rows) = self
            .iteration_actions
            .exact_cleanup_cut::<2>([&start, &end], provider.source_unit())
        else {
            return;
        };
        if matches!(&rows, [(p, Action::EndBinding { statement, symbol }), (q, Action::EndElement(ended))]
            if p == q && *statement == provider && *ended == provider && *symbol == watch.site.binding)
        {
            watch.cleanup = Some(rows);
        }
    }
    /// Run only the actual provider-exhaustion suffix, starting with the
    /// completed owned predecessor being moved out of ordinary traversal.
    /// Never execute the body again or patch a missing carried owner.
    pub(super) fn observe_nullable_carried_exit(
        &mut self,
        provider: UnitStatementId,
        mut installed: ValueState,
    ) {
        let watch = self.nullable_recurrence.as_ref().unwrap();
        let site = &watch.site;
        if watch.cleanup.is_none()
            || watch.commits != [Some(true), Some(true)]
            || installed.closures.get(&site.saved) != Some(&site.formation.expression())
        {
            return;
        }
        let mut captures = self.checker.captures_of(site.formation.expression());
        let Some(capture) = captures.next() else {
            return;
        };
        if captures.next().is_some()
            || capture.mode() != ClosureCaptureMode::Owned
            || capture.effect() != ClosureCaptureEffect::Move
            || capture.borrow_kind().is_some()
        {
            return;
        }

        let (saved, formation, capture_source) = (site.saved, site.formation, capture.source());
        let at = PlannerDropPoint::LoopExit(provider.statement());
        let mut suffix = Self::with_indices(self.checker, self.liveness.share(), Some(self));
        suffix.scope_depth = self.scope_depth;
        let start = suffix.iteration_actions.finite_cleanup_checkpoint();
        suffix.finish_iteration(at, UnitIterationExitKind::Exhaustion, &mut installed);
        suffix.drop_loop_exit(provider.statement(), &mut installed);
        let end = suffix.iteration_actions.finite_cleanup_checkpoint();
        if !installed.iterations.is_empty()
            || installed.position(saved).is_some()
            || !suffix.resource_deferred.is_empty()
        {
            return;
        }
        let Some(rows) = suffix
            .iteration_actions
            .exact_cleanup_cut::<4>([&start, &end], provider.source_unit())
        else {
            return;
        };
        let point = UnitDropPoint::LoopExit(provider);
        if rows.iter().any(|(at, _)| *at != point)
            || !matches!(&rows, [(_, Action::FinishProvider(finish)), (_, Action::EndSource(source)),
                (_, Action::Drop(child)), (_, Action::Drop(holder))]
                if *finish == provider && *source == provider
                    && child.target() == UnitDropTarget::Captured { closure: formation, source: capture_source }
                    && holder.target() == UnitDropTarget::Named(saved))
        {
            return;
        }
        self.nullable_recurrence.as_mut().unwrap().carried_exit = Some(Box::new(Terminal {
            actions: suffix.iteration_actions,
            start,
            end,
        }));
    }
}

mod scoped;
pub use scoped::SealedNullableLoop;
pub(in crate::ownership_checking::compilation_unit) use scoped::{Request, select_unique};
