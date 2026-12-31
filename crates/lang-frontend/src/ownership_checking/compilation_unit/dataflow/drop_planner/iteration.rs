//! 显式provider frame保持source；退出按词法层次和实际控制点发布顺序。
use super::{
    DropExpressionUse, DropPlanner, PlannerDropFact, PlannerDropPoint, PlannerDropTarget,
    ValueState,
};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::UnitSymbolId,
    ownership_checking::{
        OwnershipCheckingError, UnitIterationCleanupAction as Action,
        UnitIterationExitKind as Exit, UnitIterationExitPlan, UnitIterationOwnershipPlan,
        UnitLoanFact, UnitLoanTarget, UnitReceiverOwnershipFact, UnitReceiverOwnershipKind,
        UnitReceiverOwnershipTarget,
    },
    parser::Expression,
    source::Span,
    type_checking::{UnitExpressionId, UnitStatementId},
};
use std::collections::BTreeMap;

pub(super) type ArgumentRegistrations<'a> =
    BTreeMap<(UnitExpressionId, UnitExpressionId), Vec<&'a UnitLoanFact>>;
pub(super) type ReceiverRegistrations<'a> =
    BTreeMap<UnitExpressionId, Vec<&'a UnitReceiverOwnershipFact>>;

#[derive(Clone, Debug)]
pub(super) struct IterationFrame {
    pub(super) statement: UnitStatementId,
    pub(super) source_root: Option<UnitSymbolId>,
    temporary: Option<(ExpressionId, Span)>,
    element_active: bool,
    has_element: bool,
    borrowed: bool,
    scope_depth: usize,
    loop_depth: usize,
}

impl IterationFrame {
    pub(super) fn matches_completed_continue_frame(
        &self,
        statement: UnitStatementId,
        source: UnitSymbolId,
        element_active: bool,
    ) -> bool {
        self.statement == statement
            && self.source_root == Some(source)
            && self.element_active == element_active
            && self.has_element
            && self.borrowed
            && self.temporary.is_none()
    }
}

impl IterationFrame {
    /// Active element of an actual owned temporary provider.
    pub(super) fn retained_held_print_frame(
        &self,
        source: ExpressionId,
        owner_depth: usize,
    ) -> bool {
        self.source_root.is_none()
            && self.temporary.is_some_and(|(actual, _)| actual == source)
            && self.element_active
            && self.has_element
            && self.borrowed
            && self.loop_depth == 1
            && owner_depth <= self.scope_depth
    }
    pub(super) fn nullable_seed_active(&self, provider: UnitStatementId) -> bool {
        self.statement == provider && self.borrowed && self.element_active
    }

    pub(super) fn nullable_seed_idle(
        &self,
        provider: UnitStatementId,
        root: crate::name_resolution::UnitSymbolId,
    ) -> bool {
        self.statement == provider
            && self.source_root == Some(root)
            && self.borrowed
            && self.has_element
            && self.temporary.is_none()
            && !self.element_active
    }
}

impl DropPlanner<'_, '_> {
    pub(super) fn iteration(
        &mut self,
        statement: StatementId,
        source: ExpressionId,
        body: StatementId,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        let borrowed = self
            .checker
            .iterations
            .get(&UnitStatementId::new(self.checker.source_unit, statement))
            .is_none_or(|plan| plan.source().is_some());
        // A return/abort in source happens before AcquireProvider.
        if !self.expression(
            source,
            if borrowed {
                DropExpressionUse::Place
            } else {
                DropExpressionUse::Read
            },
            state,
        )? {
            return Ok(false);
        }
        let statement_id = UnitStatementId::new(self.checker.source_unit, statement);
        let map_plan = self.checker.map_iterations.get(&statement_id);
        let plan = self.checker.iterations.get(&statement_id);
        if plan.is_none() && map_plan.is_none() {
            return Err(OwnershipCheckingError::InvalidUnitArgumentPlace {
                source_unit: self.checker.source_unit.index(),
                expression: source.index(),
            });
        }
        let origin = plan
            .and_then(|plan| plan.source())
            .or_else(|| map_plan.and_then(|plan| plan.source()));
        let source_root = match origin {
            Some(UnitLoanTarget::Place(place)) => Some(place.root()),
            _ => None,
        };
        let temporary = match origin {
            Some(UnitLoanTarget::Temporary(owner)) => Some((
                owner.expression(),
                self.checker
                    .parsed
                    .ast()
                    .expressions()
                    .get(owner.expression())?
                    .span(),
            )),
            _ => None,
        };
        self.begin_conditional_loop(statement, body, state);
        self.planned_iterations.insert(statement_id);
        self.iteration_scope_depths
            .insert(statement_id, self.scope_depth);
        state.iterations.push(IterationFrame {
            statement: statement_id,
            source_root,
            temporary,
            element_active: false,
            has_element: map_plan.is_none(),
            borrowed,
            scope_depth: self.scope_depth,
            loop_depth: self.loop_boundaries.len() + 1,
        });
        // Only a completed range source can transfer this exact pending root.
        // The frame now protects it; keeping the call token would hide its exit Drop.
        if let Some(actual) = crate::ownership_checking::borrow_result::borrow_result_call(
            self.checker.parsed,
            source,
            |actual| {
                self.range_use(actual).is_some_and(|fact| {
                    fact.site() == crate::ownership_checking::RangeUseSite::Iteration
                })
            },
        ) {
            state
                .pending_borrows
                .retain(|(call, root)| *call != actual || Some(*root) != source_root);
        }
        if let Some(lane) = &mut self.alternative_terminal {
            lane.provider(statement_id, false, state);
        }
        let mut body_state = state.clone();
        if let Some(frame) = body_state.iterations.last_mut() {
            frame.element_active = true;
        }
        self.loop_boundaries.push(self.scope_depth);
        if self.is_selected_break_prefix(statement_id) {
            // The exact provider body is a block; enter its ordinary depth
            // even though the private driver consumes the two direct statements.
            self.scope_depth += 1;
            let result = self.capture_selected_break_prefix(std::mem::take(state), body_state);
            self.scope_depth -= 1;
            self.loop_boundaries.pop();
            result?;
            // The provider-local transaction independently executed the true
            // lexical remainder. The exact enclosing block consumes the tag.
            return Ok(self.conditional_break_provider_completed(statement_id));
        }
        if self.statement(body, &mut body_state)? {
            self.conditional_loop_backedge(None, &body_state);
            let nullable_cut = self.nullable_recurrence_checkpoint(statement_id);
            let marker_cut = self.marker_predecessor_start(statement_id);
            let finite = self
                .selected_loop
                .as_ref()
                .is_some_and(|txn| txn.provider(statement_id))
                .then(|| self.iteration_actions.finite_cleanup_checkpoint());

            let direct = self
                .direct_exhaustion
                .as_ref()
                .filter(|watch| watch.provider == statement_id)
                .map(|_| self.iteration_actions.finite_cleanup_checkpoint());
            self.end_iteration_element(
                PlannerDropPoint::AfterStatement(body),
                Exit::Fallthrough,
                &mut body_state,
            );

            if let Some(start) = nullable_cut {
                self.observe_nullable_provider(statement_id, start, state, &body_state);
            }
            if let Some(start) = marker_cut {
                self.observe_marker_predecessors(statement_id, body, start, state, &body_state);
            }
            if let Some(start) = direct {
                self.observe_direct_exhaustion(statement_id, body, start, state, &body_state);
            }
            if let Some(start) = finite {
                let end = self.iteration_actions.finite_cleanup_checkpoint();
                self.complete_selected_provider(statement_id, state, &body_state, [start, end]);
            }

            if self.marker_predecessor_start(statement_id).is_some() {
                // Ordinary iteration discards this actual completed predecessor.
                // The private observer transfers it once, without replaying the body.
                self.observe_marker_selected_suffix(statement_id, body_state);
            } else {
                if self.nullable_recurrence_checkpoint(statement_id).is_some() {
                    self.observe_nullable_carried_exit(statement_id, body_state);
                }
            }
        }
        self.seal_selected_continue(statement_id, state);
        self.observe_direct_continue(statement_id, state);
        self.observe_break_zero(statement_id, state);
        self.seal_direct_break(statement_id, state);
        self.loop_boundaries.pop();
        // Exhaustion is a separate path, not a cleanup continuation of break.

        let marker_zero = self.marker_predecessor_start(statement_id);
        self.finish_iteration(
            PlannerDropPoint::LoopExit(statement),
            Exit::Exhaustion,
            state,
        );
        self.drop_loop_exit(statement, state);

        if let Some(start) = marker_zero {
            self.observe_marker_zero_exhaustion(statement_id, start, state);
        }
        if let Some(lane) = &mut self.alternative_terminal {
            lane.provider(statement_id, true, state);
        }
        Ok(true)
    }

    fn end_iteration_element(
        &mut self,
        point: PlannerDropPoint,
        kind: Exit,
        state: &mut ValueState,
    ) {
        let Some(frame) = state.iterations.last_mut() else {
            return;
        };
        let statement = frame.statement;
        let record = (statement, kind, point);
        if !self.iteration_exits.contains(&record) {
            self.iteration_exits.push(record);
        }
        if !frame.element_active {
            return;
        }
        let bindings = self
            .checker
            .iterations
            .get(&statement)
            .map(|plan| plan.bindings())
            .or_else(|| {
                self.checker
                    .map_iterations
                    .get(&statement)
                    .map(|plan| plan.bindings().as_slice())
            });
        if let Some(bindings) = bindings {
            for binding in bindings.iter().rev() {
                self.iteration_actions.push((
                    point,
                    Action::EndBinding {
                        statement,
                        symbol: binding.symbol(),
                    },
                ));
            }
        }
        if frame.has_element {
            let record_index = self.iteration_actions.break_checkpoint();
            self.iteration_actions
                .push((point, Action::EndElement(statement)));
            self.checker.fresh_list_body.element_end(
                statement,
                kind,
                point.into_unit(self.checker.source_unit),
                record_index,
            );
        }
        frame.element_active = false;
    }

    pub(super) fn authenticates_selected_provider(
        &self,
        site: super::finite_selected_loop_plan::Site,
        state: &ValueState,
    ) -> bool {
        state.iterations.last().is_some_and(|frame| {
            frame.statement == site.provider
                && frame.source_root == Some(site.provider_source)
                && !frame.element_active
                && frame.has_element
                && frame.borrowed
                && frame.temporary.is_none()
        })
    }

    pub(super) fn direct_exhaustion_frame(provider: UnitStatementId, state: &ValueState) -> bool {
        state.iterations.last().is_some_and(|frame| {
            frame.statement == provider && frame.borrowed && !frame.element_active
        })
    }

    /// Independent normal planner suffix starting from an authentic exhausted
    /// predecessor. No body re-evaluation and no effect on the parent stream.
    pub(super) fn plan_exhaustion_suffix(
        &mut self,
        provider: UnitStatementId,
        tail: StatementId,
        state: ValueState,
        retired: [UnitSymbolId; 3],
    ) -> Option<super::action_source::ActionSource> {
        self.plan_terminal_suffix(Some(provider), tail, state, retired)
    }

    /// The caller must prove the actual predecessor. A skipped provider has
    /// no frame and may not synthesize an exhaustion event.
    pub(super) fn plan_terminal_suffix(
        &mut self,
        provider: Option<UnitStatementId>,
        tail: StatementId,
        mut state: ValueState,
        retired: [UnitSymbolId; 3],
    ) -> Option<super::action_source::ActionSource> {
        let mut lane = Self::with_indices(self.checker, self.liveness.share(), Some(self));
        lane.scope_depth = self.scope_depth;
        lane.owner_observation_enabled = false;
        lane.binding_depths.extend(
            state
                .values
                .iter()
                .map(|value| (value.symbol, value.scope_depth)),
        );
        if let Some(provider) = provider {
            lane.finish_iteration(
                PlannerDropPoint::LoopExit(provider.statement()),
                Exit::Exhaustion,
                &mut state,
            );
            lane.drop_loop_exit(provider.statement(), &mut state);
        } else if !state.iterations.is_empty() {
            return None;
        }
        if !lane.statement(tail, &mut state).ok()?
            || !lane.resource_deferred.is_empty()
            || !state.iterations.is_empty()
            || retired
                .iter()
                .any(|symbol| state.position(*symbol).is_some())
        {
            return None;
        }
        Some(lane.iteration_actions)
    }

    pub(super) fn finish_iteration(
        &mut self,
        point: PlannerDropPoint,
        kind: Exit,
        state: &mut ValueState,
    ) {
        let action_start = self
            .mixed_break_active
            .as_ref()
            .map(|_| self.iteration_actions.break_checkpoint());
        self.end_iteration_element(point, kind, state);
        let Some(frame) = state.iterations.pop() else {
            return;
        };
        self.iteration_actions
            .push((point, Action::FinishProvider(frame.statement)));
        if frame.borrowed {
            self.iteration_actions
                .push((point, Action::EndSource(frame.statement)));
        }
        if let (Some(active), Some(action_start)) = (&mut self.mixed_break_active, action_start) {
            active.exited(
                frame.statement,
                kind,
                point,
                state,
                self.iteration_actions.break_cleanup_since(action_start),
            );
        }
        if let Some((temporary, origin)) = frame.temporary {
            self.push_fact(PlannerDropFact::new(
                point,
                PlannerDropTarget::Temporary(temporary),
                origin,
            ));
        }
    }

    /// 最近loop若为while/loop，只清理body；不能误结束外层for。
    pub(super) fn finish_jump_iteration(
        &mut self,
        expression: ExpressionId,
        state: &mut ValueState,
    ) -> Result<(), OwnershipCheckingError> {
        if state
            .iterations
            .last()
            .is_none_or(|frame| frame.loop_depth != self.loop_boundaries.len())
        {
            return Ok(());
        }
        let point = PlannerDropPoint::ControlTransfer(expression);
        let expression_id = self.checker.unit_expression(expression);
        let observed = self.begin_completed_continue(expression_id, state);
        let selected = self.begin_selected_continue(expression_id, state);
        let broken = self.begin_completed_break(expression_id, state);
        match self
            .checker
            .parsed
            .ast()
            .expressions()
            .get(expression)?
            .payload()
        {
            Expression::Continue { .. } => {
                self.end_iteration_element(point, Exit::Continue(expression_id), state)
            }
            Expression::Break { .. } => {
                self.finish_iteration(point, Exit::Break(expression_id), state);
                // `break` 落在外层循环体内：外层循环从未提到的值留给外层出口。
                let enclosing = self.loop_spans.iter().rev().nth(1);
                let candidates = state
                    .values
                    .iter()
                    .filter(|value| {
                        !self.live_after(point).contains(&value.symbol)
                            && !Self::waits_for_loop_exit(self.checker, enclosing, value)
                    })
                    .map(|value| value.symbol)
                    .collect::<Vec<_>>();
                for symbol in candidates.into_iter().rev() {
                    // Unlike return, break continues in the enclosing scope. A
                    // surviving closure is a use even with no direct source read.
                    if !self.has_live_shared_capture(state, symbol) {
                        self.drop_named_asap(point, symbol, state);
                    }
                }
            }
            _ => {}
        }
        if let Some(start) = selected {
            self.end_selected_continue(state, start);
        }
        if let Some(start) = observed {
            self.end_completed_continue(state, start);
        }
        if let Some(start) = broken {
            self.end_completed_break(state, start);
        }
        Ok(())
    }

    /// Operand交付之后，从内到外结束provider；外围owner在此后由drop_all清理。
    pub(super) fn finish_return_iterations(
        &mut self,
        expression: ExpressionId,
        state: &mut ValueState,
    ) {
        let point = PlannerDropPoint::ControlTransfer(expression);
        self.capture_mixed_range_terminal(point.into_unit(self.checker.source_unit), state);
        self.consume_paired_range_terminal(point.into_unit(self.checker.source_unit), state);
        self.end_iteration_pending_loans(point, state, 0);
        while let Some(frame) = state.iterations.last().cloned() {
            // Each pending owner belongs to the loop depth where evaluation formed it.
            // Unwinding an inner provider must not postpone an outer-body receiver past its provider.
            self.drop_pending_temporaries(point, state, |pending| {
                pending.loop_depth >= frame.loop_depth
            });
            self.drop_deeper_than(frame.scope_depth, frame.loop_depth, point, state);
            self.finish_iteration(
                point,
                Exit::Return(self.checker.unit_expression(expression)),
                state,
            );
        }
    }

    /// 只登记已完成求值的实参，不能从同call的后续facts推测其已经建立。
    pub(super) fn register_iteration_pending_loans(
        &mut self,
        call: ExpressionId,
        argument: ExpressionId,
        state: &mut ValueState,
    ) {
        let checker = self.checker;
        // Rollbacks use a checkpoint captured by this Checker after it
        // acquired the aggregate Vec, so they can trim only this suffix.
        let source_loans = checker
            .loans
            .get(checker.source_loan_base..)
            .expect("loan rollback must preserve the preceding source prefix");
        if source_loans.is_empty() {
            return;
        }
        let by_operand = self.pending_loan_registrations.get_or_init(|| {
            let mut index = ArgumentRegistrations::new();
            // These checker rows are now stable after rollback. Appending
            // in original order preserves every matching occurrence, including duplicates.
            for loan in source_loans {
                #[cfg(test)]
                super::super::borrow_call_use::return_argument_probe::record_registration_work(0);
                if loan.call().source_unit() == checker.source_unit
                    && loan.argument().source_unit() == checker.source_unit
                {
                    index
                        .entry((loan.call(), loan.argument()))
                        .or_default()
                        .push(loan);
                }
            }
            index
        });
        let key = (
            checker.unit_expression(call),
            checker.unit_expression(argument),
        );
        let Some(loans) = by_operand.get(&key) else {
            return;
        };
        for &loan in loans {
            #[cfg(test)]
            super::super::borrow_call_use::return_argument_probe::record_registration_work(0);
            self.associate_range_outer_loan(loan, state);
            let acquisition = self.iteration_actions.begin(loan.clone());
            #[cfg(test)]
            if let Some(probe) = &mut self.origin_probe {
                probe.push(
                    super::owner_transport::origin_probe::Event::BorrowRegistered(loan.clone()),
                );
            }
            #[cfg(feature = "loan-observation-test-support")]
            super::receiver_loan_end::vpl01_private::record(
                self,
                &state.values,
                &Action::EndCallLoan(loan.clone()),
                super::receiver_loan_end::vpl01_private::Phase::Begin,
            );
            #[cfg(feature = "loan-observation-test-support")]
            super::receiver_loan_end::mbc02_private::record(
                self,
                state.lambda,
                state.iterations.is_empty(),
                &Action::EndCallLoan(loan.clone()),
                true,
            );
            state.pending_loans.push(super::model::PendingLoan(
                Action::EndCallLoan(loan.clone()),
                self.loop_boundaries.len(),
                acquisition,
            ));
        }
    }

    /// Receiver 已在实参之前求值；其loan与实参一起逆序结束。
    pub(super) fn register_iteration_receiver_loan(
        &mut self,
        call: ExpressionId,
        state: &mut ValueState,
    ) {
        let checker = self.checker;
        let source_receivers = checker
            .receiver_facts
            .get(checker.source_receiver_base..)
            .expect("receiver rollback must preserve the preceding source prefix");
        if source_receivers.is_empty() {
            return;
        }
        let by_call = self.pending_receiver_registrations.get_or_init(|| {
            let mut index = ReceiverRegistrations::new();
            // Preserve order and multiplicity of every matching physical row.
            for fact in source_receivers {
                #[cfg(test)]
                super::super::borrow_call_use::return_argument_probe::record_registration_work(1);
                if fact.call().source_unit() == checker.source_unit
                    && matches!(
                        fact.kind(),
                        UnitReceiverOwnershipKind::SharedLoan
                            | UnitReceiverOwnershipKind::ExclusiveLoan
                    )
                {
                    index.entry(fact.call()).or_default().push(fact);
                }
            }
            index
        });
        let Some(facts) = by_call.get(&checker.unit_expression(call)) else {
            return;
        };
        for &fact in facts {
            #[cfg(test)]
            super::super::borrow_call_use::return_argument_probe::record_registration_work(1);
            self.iteration_actions.begin_receiver(fact.clone());
            #[cfg(test)]
            if let Some(probe) = &mut self.origin_probe {
                probe.push(
                    super::owner_transport::origin_probe::Event::ReceiverRegistered(fact.clone()),
                );
            }
            #[cfg(feature = "loan-observation-test-support")]
            super::receiver_loan_end::vpl01_private::record(
                self,
                &state.values,
                &Action::EndReceiverLoan(fact.clone()),
                super::receiver_loan_end::vpl01_private::Phase::Begin,
            );
            state.pending_loans.push(super::model::PendingLoan(
                Action::EndReceiverLoan(fact.clone()),
                self.loop_boundaries.len(),
                None,
            ));
        }
    }

    /// 先结束被控制转移放弃的call loan，再允许drop其temporary或结束element来源。
    pub(super) fn end_iteration_pending_loans(
        &mut self,
        point: PlannerDropPoint,
        state: &mut ValueState,
        minimum_depth: usize,
    ) {
        for index in (0..state.pending_loans.len()).rev() {
            if state.pending_loans[index].1 >= minimum_depth {
                let super::model::PendingLoan(action, _, _) = state.pending_loans.remove(index);
                if let Action::EndCallLoan(loan) = &action {
                    self.observe_callback_end(point, loan);
                    if let Some(scope) = self.active_same_backing_scope {
                        scope.end(point.into_unit(self.checker.source_unit), loan);
                    }
                }
                #[cfg(test)]
                if let Action::EndCallLoan(loan) = &action
                    && let Some(probe) = &mut self.origin_probe
                {
                    probe.push(
                        super::owner_transport::origin_probe::Event::UnwindBorrowRemoved {
                            loan: loan.clone(),
                            point: point.into_unit(self.checker.source_unit),
                        },
                    );
                }
                // 只给实际由 `?` 放弃的临时接收者登记正常返回的观测资格。
                if let Action::EndReceiverLoan(receiver) = &action
                    && matches!(receiver.target(), UnitReceiverOwnershipTarget::Temporary(_))
                    && let PlannerDropPoint::ControlTransfer(exit) = point
                    && self
                        .checker
                        .typed
                        .result_propagation(self.checker.unit_expression(exit))
                        .is_some()
                {
                    self.propagating_temporary_receivers.insert(receiver.call());
                }
                if self.is_observed_borrow_source_unwind(point, &action, state) {
                    self.borrow_source_unwind_actions
                        .insert(self.iteration_actions.len());
                }
                let return_source = match &action {
                    Action::EndCallLoan(consumer) => {
                        self.take_early_return_transport(point, consumer, state)
                    }
                    _ => None,
                };
                self.iteration_actions.push((point, action));
                if let Some(source) = return_source {
                    self.iteration_actions
                        .push((point, Action::EndCallLoan(source)));
                }
            }
        }
    }

    /// 用同轮checker模板和实际drop traversal记录组合公开计划，不重新解释AST。
    pub(super) fn iteration_plans(
        &self,
    ) -> Result<Vec<UnitIterationOwnershipPlan>, OwnershipCheckingError> {
        self.planned_iterations
            .iter()
            .filter(|statement| self.checker.iterations.contains_key(statement))
            .map(|statement| {
                let mut plan = self.checker.iterations.get(statement).cloned().ok_or(
                    OwnershipCheckingError::InvalidUnitArgumentPlace {
                        source_unit: statement.source_unit().index(),
                        expression: 0,
                    },
                )?;
                for &(owner, kind, point) in &self.iteration_exits {
                    if owner == *statement {
                        plan.exits.push(UnitIterationExitPlan {
                            kind,
                            point: point.into_unit(self.checker.source_unit),
                            actions: self
                                .iteration_actions
                                .iter()
                                .filter(|(at, _)| *at == point)
                                .map(|(_, action)| action.clone())
                                .collect(),
                        });
                    }
                }
                Ok(plan)
            })
            .collect()
    }
    /// Map 不发布 element access；实际出口仍引用共享栈生成的同点完整序列。
    pub(super) fn map_iteration_plans(
        &self,
    ) -> Result<Vec<crate::ownership_checking::UnitMapIterationOwnershipPlan>, OwnershipCheckingError>
    {
        self.planned_iterations
            .iter()
            .filter(|statement| self.checker.map_iterations.contains_key(statement))
            .map(|statement| {
                let mut plan = self.checker.map_iterations.get(statement).cloned().ok_or(
                    OwnershipCheckingError::InvalidMapIteration {
                        source_unit: Some(statement.source_unit().index()),
                        statement: statement.statement().index(),
                    },
                )?;
                for &(owner, kind, point) in &self.iteration_exits {
                    if owner == *statement {
                        plan.exits.push(UnitIterationExitPlan {
                            kind,
                            point: point.into_unit(self.checker.source_unit),
                            actions: self
                                .iteration_actions
                                .iter()
                                .filter(|(at, _)| *at == point)
                                .map(|(_, action)| action.clone())
                                .collect(),
                        });
                    }
                }
                Ok(plan)
            })
            .collect()
    }
}
