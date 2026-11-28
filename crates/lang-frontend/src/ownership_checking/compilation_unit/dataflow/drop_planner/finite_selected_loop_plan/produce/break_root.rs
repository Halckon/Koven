//! Explicitly routed actual root. No suffix replay or publication.
use super::*;
use crate::ast::ItemId;
use crate::ownership_checking::UnitIterationOwnershipPlan;

pub(in super::super::super) struct IsolatedBreakRoot(pub(super) Result<Root, &'static str>);

pub(super) struct Root {
    pub(super) txn: Box<Transaction>,
    pub(super) actions: ActionSource,
    pub(super) facts: Vec<super::super::super::PlannerDropFact>,
    pub(super) template: UnitIterationOwnershipPlan,
    pub(super) scope: [BreakScopeCut; 2],
}

impl DropPlanner<'_, '_> {
    pub(in super::super::super) fn route_conditional_break_root(
        &mut self,
        root: ItemId,
    ) -> Result<bool, OwnershipCheckingError> {
        let item = UnitItemId::new(self.checker.source_unit, root);
        if !self
            .selected_loop
            .as_ref()
            .is_some_and(|txn| txn.armed.jump.is_some() && txn.armed.site.function == item)
        {
            return Ok(false);
        }
        let txn = self.selected_loop.take().expect("exact armed root");
        let start = self.iteration_actions.finite_cleanup_checkpoint();
        let flat = self.facts.len();
        let result = self.traverse_conditional_break_root(root, txn)?;
        if !start.same_record(&self.iteration_actions.finite_cleanup_checkpoint())
            || flat != self.facts.len()
            || self.isolated_conditional_break.is_some()
        {
            self.isolated_conditional_break =
                Some(IsolatedBreakRoot(Err("root contaminated dense residual")));
        } else {
            self.isolated_conditional_break = Some(IsolatedBreakRoot(result));
        }
        Ok(true)
    }

    fn traverse_conditional_break_root(
        &mut self,
        root: ItemId,
        txn: Box<Transaction>,
    ) -> Result<Result<Root, &'static str>, OwnershipCheckingError> {
        let provider = txn.armed.site.provider;
        // Fresh Planner-local dynamic carriers and ActionSource. Only immutable
        // source indices/liveness are shared. This root never runs in self.item.
        let mut isolated = Self::with_indices(self.checker, self.liveness.share(), Some(self));
        isolated.selected_loop = Some(txn);
        isolated.owner_observation_enabled = false;
        isolated.iteration_actions.enabled = self.iteration_actions.enabled;
        isolated.item(root)?;
        let checked = (|| {
            let mut txn = isolated
                .selected_loop
                .take()
                .ok_or("lost exact selected root")?;
            let scope = txn
                .break_scope_completed
                .take()
                .ok_or("no actual analyzed scope completion")?;
            let template = self
                .checker
                .iterations
                .get(&provider)
                .cloned()
                .ok_or("missing genuine provider")?;
            if isolated.planned_iterations.len() != 1
                || !isolated.planned_iterations.contains(&provider)
                || !isolated.iteration_exits.is_empty()
                || !isolated.loop_boundaries.is_empty()
                || isolated.scope_depth != 0
                || !isolated.resource_deferred.is_empty()
                || !isolated
                    .iteration_actions
                    .conditional_break_has_no_action_links()
                || !isolated.iteration_temporary_scopes.is_empty()
                || !isolated.iteration_conditional_scopes.is_empty()
                || !isolated.borrow_binding_transports.is_empty()
                || !isolated.pending_borrow_handoffs.is_empty()
                || !isolated.borrow_source_unwind_actions.is_empty()
                || !isolated.paired_range_terminals.is_empty()
                || !isolated.nested_return_seals.is_empty()
                || !isolated.conditional_receiver_facts.is_empty()
                || !isolated.owner_observations.is_empty()
                || !isolated.string_clone_loan_ends.is_empty()
                || !isolated.mixed_break_completed.is_empty()
                || !isolated.mixed_owned_wrappers.is_empty()
                || !isolated.alternative_terminals.is_empty()
            {
                return Err("uncaptured selected-root shared effect or provider obligation");
            }
            Ok(Root {
                txn,
                scope,
                template,
                actions: isolated.iteration_actions,
                facts: isolated.facts,
            })
        })();
        Ok(checked)
    }
}
