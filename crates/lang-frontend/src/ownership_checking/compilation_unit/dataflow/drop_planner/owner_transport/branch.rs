//! Observe the existing If transitions without changing cleanup or manufacturing a phi.
use super::super::nullable_lexical_resource::JoinStage;
use super::*;

impl DropPlanner<'_, '_> {
    pub(in super::super) fn owner_if_expression(
        &mut self,
        id: ExpressionId,
        condition: ExpressionId,
        then_branch: StatementId,
        else_branch: Option<StatementId>,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        self.scalar_entry_boundary(id, 0, true, state);
        let branch_usage = if self.reselected_assignment == Some(id) {
            // Keep the selected name live until the enclosing assignment commits it.
            DropExpressionUse::Place
        } else {
            self.control_result_usage(id)
        };
        self.observe_branch_condition(id, condition, state, false);
        self.observe_nested_condition(id, condition, state, false);
        self.observe_bounded_condition(id, condition, state, false);
        let condition_result = self.expression(condition, DropExpressionUse::Read, state);
        if !matches!(condition_result, Ok(true)) {
            state.branch_forward_plan = None;
            state.nested_forward = None;
            if state
                .forward_scope
                .is_some_and(|scope| scope.branch.is_some())
            {
                state.forward_scope = None;
            }
            return condition_result;
        }
        // Restore depth even when legacy traversal returns an error. Only the real
        // branch bodies and their cleanup run inside this admission boundary.
        self.scalar_entry_boundary(id, 1, true, state);
        let outcomes = self.checker.ordinary_condition_outcomes(condition);
        self.observe_branch_condition(id, condition, state, true);
        self.observe_nested_condition(id, condition, state, true);
        self.observe_bounded_condition(id, condition, state, true);
        self.prepare_forward_split(id, condition, outcomes, state);
        self.prepare_nested_forward_split(id, condition, outcomes, state);
        self.begin_owner_loop_split(id, condition, outcomes, state);
        self.conditional_break_split_enter(id, condition, outcomes, state);
        self.conditional_return_split_enter(id, condition, outcomes, state);
        self.owner_branch_depth += 1;
        super::super::action_source::lexical_owned_sibling::start_if(
            self,
            id,
            condition,
            (then_branch, else_branch),
            outcomes,
            state,
        );
        let result = self.owner_if_edges(
            id,
            (then_branch, else_branch),
            outcomes,
            branch_usage,
            state,
        );
        self.owner_branch_depth -= 1;
        if result.is_err() {
            state.branch_forward_plan = None;
            state.nested_forward = None;
            if state
                .forward_scope
                .is_some_and(|scope| scope.branch.is_some())
            {
                state.forward_scope = None;
            }
        }
        result
    }

    fn owner_if_edges(
        &mut self,
        id: ExpressionId,
        (then_branch, else_branch): (StatementId, Option<StatementId>),
        (reaches_then, reaches_else): (bool, bool),
        branch_usage: DropExpressionUse,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        let checkpoint = self.owner_observation.as_ref().and_then(|observation| {
            self.owner_observation_active()
                .then_some(observation.events.len())
        });
        if reaches_then
            && reaches_else
            && let Some(otherwise) = else_branch
        {
            self.partial_resource
                .begin_if(self.checker, id, [then_branch, otherwise], state);
        }
        let base = state.clone();
        let branch_plan = base.branch_forward_plan;
        let nested_plan = base.nested_forward;
        let bounded_plan = base.bounded_forward;
        let single_plan = base.single_continuation;
        let multi_plan = base.multi_continuation;
        let mut branch_states = Vec::new();
        let mut result_take = None;
        let mut then_terminated = false;
        let mut else_terminated = false;
        let branch_fact_start = self.facts.len();
        if reaches_then {
            #[cfg(test)]
            self.origin_branch(id, super::origin_probe::BranchRole::Enter(0));
            let mut then_state = base.clone();
            self.enter_forward_arm(id, true, &mut then_state);
            self.enter_nested_forward_arm(id, true, &mut then_state);
            self.enter_bounded_arm(id, true, &mut then_state);
            self.start_nested_choice_arm(id, 0);
            self.drop_branch_entry(id, 0, &[], &mut then_state);
            self.begin_owner_loop_arm(id, 0, then_branch, &then_state);
            self.conditional_break_arm_enter(id, then_branch, &then_state);
            self.conditional_return_arm_enter(id, then_branch, &then_state);
            self.enter_root_branch_arm(id, 0);
            self.scalar_entry_boundary(id, 2, true, &then_state);
            let computed = self.computed_callee_arm_start(id, 0, &then_state);
            let named = self.named_callable_arm_input(id, 0, &then_state);
            let callback = self.start_callback_cleanup_arm(id, 0);
            let alias = self.start_alias_arm(id, 0);
            let pick = self.checker.unit_expression(id);
            self.alias_cleanup
                .previous_pick
                .arm(pick, 0, self.facts.len(), &then_state);
            self.lexical_replacement
                .start_arm(0, &self.iteration_actions);
            let tested = if reaches_else {
                self.begin_result_test(id, &then_state)
            } else {
                None
            };
            let evaluated = self.evaluate_control_body(then_branch, branch_usage, &mut then_state);
            if tested.is_some() && evaluated.is_err() {
                self.partial_resource.when_arm = None;
            }
            self.leave_root_branch_arm(id, 0);
            let (then_tail, then_result) = evaluated?;
            then_terminated = !then_result.continues;
            if then_result.continues {
                self.drop_branch_exit(id, 0, &mut then_state);
                self.pending_owned_abort
                    .edge(self.checker, id, 0, then_tail, &then_state);
                self.observe_selected_arm(id, 0, then_tail, &then_state);
                if let Some(active) = &mut self.mixed_owned_wrapper {
                    active.arm(id, 0, then_tail, &then_state, self.checker.parsed);
                }
                self.computed_callee_arm_finish(id, 0, then_tail, computed);
                self.finish_named_callable_arm(id, 0, then_tail, &then_state, named);
                self.finish_callback_cleanup_arm(id, 0, callback);
                self.finish_alias_arm(id, 0, alias);
                self.alias_cleanup
                    .previous_pick
                    .edge(pick, 0, &self.facts, &then_state);
            }
            #[cfg(test)]
            self.origin_branch(
                id,
                super::origin_probe::BranchRole::Exit(0, then_result.continues),
            );
            self.scalar_entry_boundary(id, 4, then_result.continues, &then_state);
            self.finish_owner_loop_arm(id, 0, then_tail, &then_result, &then_state);
            self.conditional_break_arm_finish(id, then_tail, &then_result, &then_state);
            self.conditional_return_arm_finish(id, then_tail, &then_result, &then_state);
            self.lexical_replacement.end_arm(
                then_result.continues,
                &then_state,
                &self.iteration_actions,
            );
            result_take = tested.filter(|&initializer| {
                self.finish_result_test(initializer, state, &then_state) && then_result.continues
            });
            if then_result.continues {
                branch_states.push(then_state);
            }
            if let Some(choice) = &mut self.owner_choice {
                choice.edge_completed(
                    self.checker.unit_expression(id),
                    0,
                    then_tail.map(|tail| self.checker.unit_expression(tail)),
                    then_result.continues,
                );
            }
        }
        let then_events = self.take_owner_edge(checkpoint);
        if reaches_else {
            #[cfg(test)]
            self.origin_branch(id, super::origin_probe::BranchRole::Enter(1));
            if let Some(else_branch) = else_branch {
                let mut else_state = base;
                self.enter_forward_arm(id, false, &mut else_state);
                self.enter_nested_forward_arm(id, false, &mut else_state);
                self.enter_bounded_arm(id, false, &mut else_state);
                self.start_nested_choice_arm(id, 1);
                self.drop_branch_entry(id, 1, &[], &mut else_state);
                self.begin_owner_loop_arm(id, 1, else_branch, &else_state);
                self.enter_root_branch_arm(id, 1);
                self.scalar_entry_boundary(id, 5, true, &else_state);
                let computed = self.computed_callee_arm_start(id, 1, &else_state);
                let named = self.named_callable_arm_input(id, 1, &else_state);
                let callback = self.start_callback_cleanup_arm(id, 1);
                let alias = self.start_alias_arm(id, 1);
                let pick = self.checker.unit_expression(id);
                self.alias_cleanup
                    .previous_pick
                    .arm(pick, 1, self.facts.len(), &else_state);
                self.lexical_replacement
                    .start_arm(1, &self.iteration_actions);
                let evaluated =
                    self.evaluate_control_body(else_branch, branch_usage, &mut else_state);
                self.leave_root_branch_arm(id, 1);
                let (else_tail, else_result) = evaluated?;
                else_terminated = !else_result.continues;
                if else_result.continues {
                    self.drop_branch_exit(id, 1, &mut else_state);
                    self.pending_owned_abort
                        .edge(self.checker, id, 1, else_tail, &else_state);
                    self.observe_selected_arm(id, 1, else_tail, &else_state);
                    if let Some(active) = &mut self.mixed_owned_wrapper {
                        active.arm(id, 1, else_tail, &else_state, self.checker.parsed);
                    }
                    self.computed_callee_arm_finish(id, 1, else_tail, computed);
                    self.finish_named_callable_arm(id, 1, else_tail, &else_state, named);
                    self.finish_callback_cleanup_arm(id, 1, callback);
                    self.finish_alias_arm(id, 1, alias);
                    self.alias_cleanup
                        .previous_pick
                        .edge(pick, 1, &self.facts, &else_state);
                }
                #[cfg(test)]
                self.origin_branch(
                    id,
                    super::origin_probe::BranchRole::Exit(1, else_result.continues),
                );
                self.scalar_entry_boundary(id, 7, else_result.continues, &else_state);
                self.finish_owner_loop_arm(id, 1, else_tail, &else_result, &else_state);
                self.lexical_replacement.end_arm(
                    else_result.continues,
                    &else_state,
                    &self.iteration_actions,
                );
                if else_result.continues {
                    if result_take.is_some() && self.function_tail == Some(id) {
                        self.drop_retained_result(id, state, &mut else_state);
                    }
                    branch_states.push(else_state);
                }
                if let Some(choice) = &mut self.owner_choice {
                    choice.edge_completed(
                        self.checker.unit_expression(id),
                        1,
                        else_tail.map(|tail| self.checker.unit_expression(tail)),
                        else_result.continues,
                    );
                }
            } else {
                // Observe only the strictly admitted nested tail on this actual implicit edge.
                // All legacy cleanup remains in the same order.
                let mut implicit = base;
                implicit.bounded_forward = None;
                self.enter_single_arm(id, false, &mut implicit);
                self.enter_multi_arm(id, false, &mut implicit);
                if then_terminated {
                    self.enter_forward_arm(id, false, &mut implicit);
                } else {
                    implicit.branch_forward_plan = None;
                    if implicit
                        .forward_scope
                        .is_some_and(|scope| scope.branch.is_some())
                    {
                        implicit.forward_scope = None;
                    }
                }
                let nested_implicit = implicit.nested_forward.is_some_and(|nested| {
                    use crate::ownership_checking::UnitBorrowNestedForwardTopology;
                    match nested.plan.topology {
                        UnitBorrowNestedForwardTopology::NestedThenTail => {
                            nested.ready_split == Some(0)
                        }
                        UnitBorrowNestedForwardTopology::NestedElseCascadeTail => {
                            nested.ready_split == Some(1)
                        }
                        _ => false,
                    }
                });
                if then_terminated && nested_implicit {
                    self.enter_nested_forward_arm(id, false, &mut implicit);
                } else {
                    implicit.nested_forward = None;
                }
                self.conditional_break_implicit(id, false, &implicit);
                self.conditional_return_implicit(id, false, &implicit);
                let skipped = self
                    .skipped_direct
                    .as_ref()
                    .filter(|watch| watch.control.expression() == id)
                    .map(|_| self.iteration_actions.finite_cleanup_checkpoint());
                self.drop_branch_entry(id, 1, &[], &mut implicit);
                self.drop_branch_exit(id, 1, &mut implicit);
                if result_take.is_some() && self.function_tail == Some(id) {
                    self.drop_retained_result(id, state, &mut implicit);
                }
                self.conditional_break_implicit(id, true, &implicit);
                if let Some(start) = skipped {
                    self.observe_skipped_direct(start, &implicit);
                }
                self.conditional_return_implicit(id, true, &implicit);
                self.observe_single_hole(&implicit);
                self.observe_multi_hole(&implicit);
                #[cfg(test)]
                self.origin_branch(id, super::origin_probe::BranchRole::Exit(1, true));
                branch_states.push(implicit);
            }
        }
        let else_events = self.take_owner_edge(checkpoint);
        if self.owner_observation_active() {
            if let (Some(then_events), Some(else_events)) = (then_events, else_events) {
                // A terminated arm has no continuation state. Its explicit return
                // event and complete cleanup are checked by both replays.
                let same_owners = match branch_states.as_slice() {
                    // No live join is needed when both arms terminate. The event
                    // validators require explicit terminal cleanup on every leaf.
                    [] | [_] => true,
                    [left, right] => {
                        left.values.len() == right.values.len()
                            && left.values.iter().all(|value| {
                                value.owner.is_some()
                                    && right.position(value.symbol).is_some_and(|index| {
                                        right.values[index].owner == value.owner
                                    })
                            })
                    }
                    _ => false,
                };
                if same_owners {
                    if !self.conditional_return_split_finish(
                        id,
                        &then_events,
                        &else_events,
                        branch_states.len(),
                    ) && !self.conditional_break_split_finish(
                        id,
                        &then_events,
                        &else_events,
                        branch_states.len(),
                    ) && !self.finish_owner_loop_split(
                        id,
                        &then_events,
                        &else_events,
                        branch_states.len(),
                    ) {
                        self.owner_event(UnitOwnerTransportEvent::If {
                            control: self.checker.unit_expression(id),
                            then_events,
                            else_events,
                        });
                    }
                } else {
                    self.reject_owner_expression(id, UnitOwnerUnsupportedReason::MissingOwner);
                }
            } else {
                // Unsupported edges cannot publish a partial trace.
                self.reject_owner_expression(id, UnitOwnerUnsupportedReason::Syntax);
            }
        }
        #[cfg(test)]
        self.origin_branch(
            id,
            super::origin_probe::BranchRole::JoinInputs(branch_states.len()),
        );
        let continues = !branch_states.is_empty();
        self.observe_nullable_lexical_join(
            id,
            (reaches_then, reaches_else),
            &branch_states,
            JoinStage::BeforeNullSettle,
        );
        #[cfg(test)]
        super::super::c1_raw_join_probe::branch(
            self,
            id,
            super::super::c1_raw_join_probe::Phase::BeforeNullSettle,
            (reaches_then, reaches_else),
            &branch_states,
        );
        if reaches_then
            && reaches_else
            && let [then_state, else_state] = branch_states.as_mut_slice()
        {
            self.settle_null_exit(id, [then_state, else_state]);
        }
        self.observe_branch_join(
            branch_plan,
            then_terminated,
            else_terminated,
            &branch_states,
        );
        let nested_continuation = self.observe_nested_join(
            nested_plan,
            id,
            then_terminated,
            else_terminated,
            &branch_states,
            state,
        );
        self.observe_bounded_join(
            bounded_plan,
            id,
            then_terminated,
            else_terminated,
            &branch_states,
            state,
        );
        let single_resume = self.observe_single_join(
            single_plan,
            id,
            then_terminated,
            else_terminated,
            &branch_states,
            state,
        );
        let multi_resume = self.observe_multi_join(
            multi_plan,
            id,
            then_terminated,
            else_terminated,
            &branch_states,
            state,
        );
        self.begin_guarded_teardown(id, &branch_states);
        #[cfg(test)]
        super::super::selected_capture_replay::select(id, &mut branch_states);
        if reaches_then
            && reaches_else
            && !then_terminated
            && !else_terminated
            && let Some(site) = self.alternative_site
            && site.is_split(id)
        {
            self.plan_alternative_terminal_tail(site, &branch_states);
        }
        self.comma_when.gate_edges(
            self.checker.unit_expression(id),
            &branch_states,
            reaches_then && reaches_else && !then_terminated && !else_terminated,
            &self.facts,
        );
        if reaches_then && reaches_else && !then_terminated && !else_terminated {
            // Keep the untouched owner until the real lexical exit. Reuse the
            // two-edge certificate only for a direct, checked payload take.
            if self.function_tail != Some(id)
                && let Some(take) = result_take
                && let [incoming] = state.values.as_slice()
                && let [taken, retained] = branch_states.as_slice()
                && super::super::partial_resource::settled(retained)
            {
                self.partial_resource.when_join = super::super::when_resource::Candidate::observe(
                    self.checker,
                    &self.loan_region_index,
                    id,
                    (0, 1, take),
                    incoming,
                    (state, taken, retained),
                )
                .map(Box::new);
            }
            self.partial_resource.observe_if(
                self.checker,
                id,
                [Some(then_branch), else_branch],
                state,
                &branch_states,
                (
                    self.facts.len(),
                    &self.facts[branch_fact_start..],
                    &self.loan_region_index,
                ),
            );
        }
        self.partial_resource
            .discard_unsealed_if(self.checker.unit_expression(id));
        if branch_states.len() == 2 {
            self.settle_replaced_exits(id, &[0, 1], &mut branch_states);
        }
        #[cfg(test)]
        super::super::c1_raw_join_probe::branch(
            self,
            id,
            super::super::c1_raw_join_probe::Phase::BeforeMerge,
            (reaches_then, reaches_else),
            &branch_states,
        );
        self.observe_nullable_lexical_join(
            id,
            (reaches_then, reaches_else),
            &branch_states,
            JoinStage::BeforeMerge,
        );
        self.partial_resource.observe_guarded_before(
            self.checker,
            id,
            (reaches_then, reaches_else),
            (state, &branch_states),
            (&self.facts[branch_fact_start..], &self.resource_deferred),
        );
        #[cfg(test)]
        super::super::cb_retained_map_raw::branch(self, id, &branch_states, false);
        if reaches_then && reaches_else && !then_terminated && !else_terminated {
            self.settle_returned_result_capture_choice(
                id,
                state,
                &mut branch_states,
                branch_fact_start,
            );
        }
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        super::super::private_lexical_1498::settle_private_tail(
            self,
            id,
            (reaches_then, reaches_else),
            state,
            &mut branch_states,
            branch_fact_start,
        );
        if branch_states.len() == 2 {
            self.settle_conditional_branches(id, &[0, 1], &mut branch_states);
        }
        *state = self.merge_resource_states(id, branch_states);
        #[cfg(test)]
        super::super::cb_retained_map_raw::branch(self, id, std::slice::from_ref(state), true);
        self.partial_resource.observe_guarded_after(
            self.checker,
            id,
            state,
            &self.resource_deferred,
        );
        self.observe_nullable_lexical_join(
            id,
            (reaches_then, reaches_else),
            std::slice::from_ref(state),
            JoinStage::AfterMerge,
        );
        #[cfg(test)]
        super::super::c1_raw_join_probe::branch(
            self,
            id,
            super::super::c1_raw_join_probe::Phase::AfterMerge,
            (reaches_then, reaches_else),
            std::slice::from_ref(state),
        );
        self.resume_single_join(single_resume, state);
        self.resume_multi_join(multi_resume, state);
        self.resume_nested_join(nested_continuation, state);
        self.scalar_entry_boundary(id, 8, continues, state);
        self.finish_owner_loop_join(id, state);
        self.conditional_break_if_completed(id, continues, state);
        self.conditional_return_if_completed(id, continues, state);
        Ok(continues)
    }

    // Keep legacy Return traversal and cleanup in the same order, independent
    // of whether this observation is enabled or supported.
    pub(in super::super) fn owner_return_expression(
        &mut self,
        id: ExpressionId,
        value: Option<ExpressionId>,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        self.prepare_forward_return(id, value, state);
        let result = self.owner_return_expression_inner(id, value, state);
        if state
            .forward_scope
            .is_some_and(|scope| scope.branch.is_some())
        {
            state.forward_scope = None;
        }
        state.branch_forward_plan = None;
        state.nested_forward = None;
        state.bounded_forward = None;
        state.single_continuation = None;
        state.multi_continuation = None;
        state.multi_merge = None;
        result
    }

    fn owner_return_expression_inner(
        &mut self,
        id: ExpressionId,
        value: Option<ExpressionId>,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        let return_consumer = if let Some(value) = value {
            let outer = self.enter_returned_value(value)?;
            let result = self.evaluate_owner_expression(value, DropExpressionUse::Consume, state);
            self.returned_value = outer;
            let result = result?;
            if !result.continues {
                return Ok(false);
            }
            self.deliver_conditional_return(id, value, result.owner.as_ref(), state);
            self.deliver_open_loop_return(id, value, result.owner.as_ref(), state);
            // Preserve the actual payload carrier before the existing cleanup, not a P projection.
            self.deliver_replace_return_consumer(id, value, result, state)
        } else {
            None
        };
        if value.is_none() {
            self.observe_named_callable_transfer(id);
        }
        self.observe_branch_return(state, false);
        self.observe_nested_return(id, state, false);
        self.observe_bounded_return(id, state, false);
        let frontier = self.facts.len();
        self.finish_return_iterations(id, state);
        let partial = self
            .partial_resource
            .take_return(self.checker, id, state, &self.facts)
            .map(|candidate| (candidate, self.facts.len()));
        let guarded = self.partial_resource.take_guarded_return(
            self.checker,
            id,
            state,
            &self.facts,
            &self.resource_deferred,
        );
        if value.is_none()
            && let Some(watch) = self.partial_resource.fresh_loop.as_mut()
        {
            watch.before_outer_return(
                self.checker,
                self.owner_controls.current(),
                id,
                &self.loop_boundaries,
                state,
            );
        }
        self.partial_resource.before_guarded_third_return(
            self.checker,
            id,
            value.is_none(),
            state,
            &self.facts,
            &self.resource_deferred,
        );
        self.drop_all(PlannerDropPoint::ControlTransfer(id), state);
        self.partial_resource
            .seal_guarded_third_return(self.checker, id, state, &self.facts);
        if let Some(watch) = guarded {
            self.partial_resource
                .seal_guarded_return(self.checker, watch, state, &self.facts);
        }
        if let Some((candidate, start)) = partial {
            self.partial_resource
                .seal_return(self.checker, id, candidate, &self.facts[start..]);
        }
        self.finish_conditional_return(id, state);
        self.finish_open_loop_return(id, state);
        if let Some(consumer) = return_consumer
            && let Some(transaction) = self.owner_loop.as_mut()
        {
            transaction.complete_replace_return_consumer(consumer);
        }
        if self.owner_branch_depth != 0 {
            if value.is_none() {
                self.owner_event(UnitOwnerTransportEvent::UnitReturn {
                    expression: self.checker.unit_expression(id),
                });
            } else if !self.conditional_return_cleaned(id) {
                self.reject_owner_expression(id, UnitOwnerUnsupportedReason::Syntax);
            }
        }
        self.observe_branch_return(state, true);
        self.observe_nested_return(id, state, true);
        self.observe_bounded_return(id, state, true);
        #[cfg(test)]
        if let Some(probe) = self.partial_resource.outer_probe.as_mut() {
            probe.transfer(
                self.checker,
                self.owner_controls.current(),
                (
                    super::super::partial_resource::fresh_loop::TransferExit::Return,
                    id,
                ),
                &self.loop_boundaries,
                state,
                &self.facts[frontier..],
            );
        }
        if let Some(watch) = &mut self.partial_resource.fresh_loop {
            use super::super::partial_resource::fresh_loop::TransferExit;

            watch.observe_transfer(
                self.checker,
                (TransferExit::Return, id),
                self.owner_controls.current(),
                &self.loop_boundaries,
                &self.facts[frontier..],
                state,
            );
        }
        Ok(false)
    }

    fn take_owner_edge(
        &mut self,
        checkpoint: Option<usize>,
    ) -> Option<Vec<UnitOwnerTransportEvent>> {
        if !self.owner_observation_active() {
            return None;
        }
        let checkpoint = checkpoint?;
        let observation = self.owner_observation.as_mut()?;
        Some(observation.events.split_off(checkpoint))
    }
}
