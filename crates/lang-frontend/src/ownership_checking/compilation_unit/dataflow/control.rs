//! Control result 的 ownership dataflow 与 branch usage 规范化。

use crate::{
    ast::{ExpressionId, StatementId},
    ownership_checking::OwnershipCheckingError,
    parser::{BinaryOperator, Expression, Statement, WhenCondition, WhenEntry},
    type_checking::Copyability,
};

use super::{Checker, ExpressionUse, Flows, State, flow::merge_optional_state};

/// Normal successors of an evaluated selector. Abrupt flow stays with the caller.
pub(super) struct SelectorEdges<T> {
    pub(super) matched: Option<T>,
    pub(super) missed: Option<T>,
}

impl<T: Clone> SelectorEdges<T> {
    /// A selector that has only an undifferentiated normal state uses that state
    /// on both possible outcomes, never an invented state on an unreachable one.
    pub(super) fn from_normal(normal: Option<T>, (can_match, can_miss): (bool, bool)) -> Self {
        match (can_match, can_miss) {
            (true, true) => Self {
                matched: normal.clone(),
                missed: normal,
            },
            (true, false) => Self {
                matched: normal,
                missed: None,
            },
            (false, true) => Self {
                matched: None,
                missed: normal,
            },
            (false, false) => Self {
                matched: None,
                missed: None,
            },
        }
    }
}

impl Checker<'_> {
    pub(super) fn check_if(
        &mut self,
        control: ExpressionId,
        condition: ExpressionId,
        arms: (StatementId, Option<StatementId>),
        state: State,
        branch_usage: ExpressionUse,
        escaping: bool,
    ) -> Result<Flows, OwnershipCheckingError> {
        self.check_if_delivery(
            control,
            condition,
            arms,
            state,
            (branch_usage, escaping),
            None,
        )
    }

    pub(super) fn check_if_delivery(
        &mut self,
        control: ExpressionId,
        condition: ExpressionId,
        arms: (StatementId, Option<StatementId>),
        state: State,
        (branch_usage, escaping): (ExpressionUse, bool),
        terminal_lookups: Option<[ExpressionId; 2]>,
    ) -> Result<Flows, OwnershipCheckingError> {
        let candidate = self.prefix_plan(control);
        let scoped_guard = self.observes_exact_guard(control, condition);
        let evaluation =
            self.evaluate_guard_once(condition, state, candidate.is_some() || scoped_guard)?;
        let mut unchanged = candidate.is_none()
            || evaluation.preserves_legacy_prefix(self.unit_expression(condition));
        if scoped_guard {
            self.record_exact_guard(control, condition, evaluation.exact);
        }
        let original = evaluation.entry;
        let mut prefix = evaluation.flows;
        let Some(base) = prefix.next.take() else {
            return Ok(prefix);
        };
        let (then_branch, else_branch) = arms;
        let (reaches_then, reaches_else) = self.ordinary_condition_outcomes(condition);
        unchanged &= reaches_then && reaches_else;
        let range_entry = self
            .range_join_arm
            .as_ref()
            .filter(|arm| arm.control == control && reaches_then && reaches_else)
            .and_then(|arm| arm.original_loan(&base))
            .cloned();
        let independent_entry = self
            .independent_range_arm
            .as_ref()
            .filter(|arm| arm.control() == control && reaches_then && reaches_else)
            .and_then(|arm| arm.loan(&base))
            .cloned();
        let mut independent_arms = [false; 2];
        let mut range_arms = [false; 2];
        let alias_entry = self
            .alias_range_replacement
            .as_ref()
            .filter(|site| site.control == control && reaches_then && reaches_else)
            .and_then(|site| site.loans(self, &base));
        let mut alias_arms = [false; 2];
        let selected_capture = self
            .guarded_capture_site
            .filter(|site| site.control == self.unit_expression(control));
        let diagnostic_count = self.diagnostics.len();
        let computed = self
            .computed_callee_site
            .as_ref()
            .filter(|site| site.split == self.unit_expression(control))
            .cloned();
        let mut computed_arms = [None, None];
        let mut capture_arms = [None, None];
        let mut check_arm = |checker: &mut Self,
                             index,
                             body: Option<StatementId>,
                             mut state: State| {
            let delivery_start = checker.value_deliveries.len();
            checker.release_branch_captures(control, index, &mut state);
            let scoped =
                body.and_then(|body| checker.conditional_else_scope(control, index, body, &state));
            let flows = if let Some(lookups) = terminal_lookups {
                // These arms consist solely of the previously identified call.
                // Give each arm only its own borrow-return permission.
                checker.check_borrow_return(lookups[index], state)?
            } else if let Some((outer, scope)) = scoped {
                let carrier = scope.carrier;
                let previous = checker.inline_range.replace(scope);
                let previous_allowed = checker.allowed_borrow_call.replace(carrier);
                let loan_start = checker.loans.len();
                let diagnostics = checker.diagnostics.len();
                let inner = checker.check_control_body(
                    body.unwrap(),
                    state,
                    ExpressionUse::Place {
                        parameter_span: None,
                    },
                    escaping,
                );
                let result = inner.map(|mut flows| {
                    if flows.next.is_some()
                        && checker.diagnostics.len() == diagnostics
                        && checker
                            .inline_range
                            .as_ref()
                            .is_some_and(|range| range.loan.is_some())
                        && let Some(handoff) = checker.record_range_use(
                            carrier,
                            crate::ownership_checking::RangeUseSite::Call(
                                checker.unit_expression(outer),
                            ),
                            loan_start,
                        )
                    {
                        handoff.continue_to(
                            super::ActiveLoanOwner::Call(checker.unit_expression(outer)),
                            &mut flows,
                        );
                        checker.capture_conditional_else(control, carrier);
                    }
                    flows
                });
                checker.inline_range = previous;
                checker.allowed_borrow_call = previous_allowed;
                result?
            } else if let Some(body) = body {
                if let Some((outer, right)) =
                    checker.range_first_list_arm(control, index, body, &state)
                {
                    checker.check_range_first_list_arm(outer, control, right, body, state)?
                } else {
                    checker.check_control_body(body, state, branch_usage, escaping)?
                }
            } else {
                Flows::next(state)
            };
            if let Some((entry, arm)) = independent_entry
                .as_ref()
                .zip(checker.independent_range_arm.as_ref())
            {
                independent_arms[index] = arm.verifies(
                    index,
                    entry,
                    &flows,
                    &checker.value_deliveries[delivery_start..],
                );
            }
            if let Some((entry, arm)) = range_entry.as_ref().zip(checker.range_join_arm.as_ref()) {
                range_arms[index] = arm.verifies_arm(
                    index,
                    entry,
                    &flows,
                    &checker.value_deliveries[delivery_start..],
                );
            }
            if let Some((entry, site)) = alias_entry
                .as_ref()
                .zip(checker.alias_range_replacement.as_ref())
            {
                alias_arms[index] = site.verifies(checker, index, entry, &flows, delivery_start);
            }
            if let Some(entry) = &original {
                unchanged &= checker.prefix_unchanged(entry, &flows);
            }
            let split = checker.unit_expression(control);
            if let Some(chosen) = checker
                .test_state
                .selected_owned_loop
                .as_deref_mut()
                .filter(|c| c.split(split))
            {
                use super::drop_planner::finite_selected_loop_plan::Stage;
                chosen.flow(
                    if index == 0 {
                        Stage::TrueArm
                    } else {
                        Stage::FalseArm
                    },
                    &flows,
                );
            }
            if let Some(prefix) = &mut checker.named_callable_prefix {
                prefix.arm(split, index, &flows);
            }
            checker.observe_callback_arm(split, index, &flows);
            checker.conditional_alias_arm(split, index, &flows);
            if checker.diagnostics.len() == diagnostic_count {
                checker.observe_conditional_for_arm(control, index, flows.next.as_ref());
            }
            checker.previous_pick_arm(split, index, &flows);
            checker.replacement_choice.observe_arm(split, index, &flows);
            computed_arms[index] = computed.as_ref().and_then(|site| site.arm(index, &flows));
            capture_arms[index] = selected_capture.and_then(|site| site.arm(index, &flows));
            #[cfg(test)]
            let selected = super::tests::selected_capture_probe::branch(split, index, &flows);
            #[cfg(not(test))]
            let selected = true;
            if selected {
                prefix.merge(flows);
            }
            Ok::<(), OwnershipCheckingError>(())
        };
        if reaches_then {
            check_arm(self, 0, Some(then_branch), base.clone())?;
        }
        if reaches_else {
            check_arm(self, 1, else_branch, base)?;
        }
        if let Some((entry, arm)) = range_entry.as_ref().zip(self.range_join_arm.as_mut()) {
            arm.proven = range_arms == [true, true]
                && self.diagnostics.len() == diagnostic_count
                && prefix
                    .next
                    .as_ref()
                    .and_then(|state| arm.original_loan(state))
                    == Some(entry);
        }
        if let Some((entry, arm)) = independent_entry
            .as_ref()
            .zip(self.independent_range_arm.as_mut())
        {
            arm.proven = independent_arms == [true, true]
                && self.diagnostics.len() == diagnostic_count
                && prefix.next.as_ref().and_then(|state| arm.loan(state)) == Some(entry);
        }
        if let Some((entry, site)) = alias_entry
            .as_ref()
            .zip(self.alias_range_replacement.as_ref())
        {
            let ok = alias_arms == [true, true]
                && self.diagnostics.len() == diagnostic_count
                && prefix
                    .next
                    .as_ref()
                    .and_then(|state| site.loans(self, state))
                    .as_ref()
                    == Some(entry);
            self.alias_range_replacement.as_mut().unwrap().proven = ok;
        }
        if computed.is_some()
            && let Some(site) = &mut self.computed_callee_site
        {
            site.observe(computed_arms);
        }
        if let Some(site) = selected_capture {
            let pair = (self.diagnostics.len() == diagnostic_count)
                .then(|| site.pair(capture_arms))
                .flatten();
            self.guarded_capture_inputs
                .entry(site.control)
                .and_modify(|prior| {
                    if *prior != pair {
                        *prior = None;
                    }
                })
                .or_insert(pair);
        }
        if unchanged && let (Some(plan), Some(entry)) = (candidate, original) {
            self.prefix_complete(plan, entry);
        }
        Ok(prefix)
    }

    pub(super) fn check_when(
        &mut self,
        control: ExpressionId,
        subject: Option<ExpressionId>,
        entries: &[WhenEntry],
        state: State,
        branch_usage: ExpressionUse,
        escaping: bool,
    ) -> Result<Flows, OwnershipCheckingError> {
        self.check_when_delivery(
            control,
            subject,
            entries,
            state,
            (branch_usage, escaping),
            None,
        )
    }

    pub(super) fn check_when_delivery(
        &mut self,
        control: ExpressionId,
        subject: Option<ExpressionId>,
        entries: &[WhenEntry],
        state: State,
        delivery: (ExpressionUse, bool),
        terminal_lookups: Option<[ExpressionId; 2]>,
    ) -> Result<Flows, OwnershipCheckingError> {
        let mut prefix = Flows::next(state);
        if let Some(subject) = subject {
            prefix = self.check_nullable_when_subject(control, subject, prefix)?;
        }
        let Some(mut unmatched) = prefix.next.take() else {
            return Ok(prefix);
        };
        self.begin_nullable_when(control)?;
        let mut branches = Flows::default();
        let control_id = self.unit_expression(control);
        let closed_after = self.typed.when_closed_after(control_id);
        for (entry_index, entry) in entries
            .iter()
            .take(closed_after.unwrap_or(entries.len()))
            .enumerate()
        {
            if entry.else_span.is_some() {
                branches.merge(self.check_nullable_when_body(
                    control,
                    entry_index,
                    entry.body,
                    unmatched,
                    delivery,
                    terminal_lookups.map(|calls| calls[entry_index]),
                )?);
                prefix.merge(branches);
                return Ok(prefix);
            }
            let mut condition_state = Some(unmatched);
            let mut body_state = None;
            let selector_count = self
                .typed
                .when_final_selector_count(control_id, entry_index)
                .unwrap_or(entry.conditions.len());
            for condition in entry.conditions.iter().take(selector_count) {
                let Some(current) = condition_state.take() else {
                    break;
                };
                let expression = match condition {
                    WhenCondition::Expression(expression)
                    | WhenCondition::Contains { expression, .. } => Some(*expression),
                    WhenCondition::TypeTest { .. } => None,
                };
                if let Some(expression) = expression {
                    let mut flows =
                        self.check_expression(expression, current, ExpressionUse::Read)?;
                    let (can_match, can_miss) = if subject.is_none() {
                        self.ordinary_condition_outcomes(expression)
                    } else {
                        (true, true)
                    };
                    self.observe_alias_when_selector(
                        control_id,
                        expression,
                        (can_match, can_miss),
                        flows.next.is_some(),
                    );
                    let edges =
                        SelectorEdges::from_normal(flows.next.take(), (can_match, can_miss));
                    merge_optional_state(&mut body_state, edges.matched);
                    condition_state = edges.missed;
                    prefix.merge(flows);
                } else {
                    merge_optional_state(&mut body_state, Some(current.clone()));
                    condition_state = Some(current);
                }
            }
            if let Some(body_state) = body_state {
                branches.merge(self.check_nullable_when_body(
                    control,
                    entry_index,
                    entry.body,
                    body_state,
                    delivery,
                    terminal_lookups.map(|calls| calls[entry_index]),
                )?);
            }
            let Some(next) = condition_state else {
                prefix.merge(branches);
                return Ok(prefix);
            };
            unmatched = next;
        }
        if closed_after.is_none() {
            self.release_branch_captures(control, entries.len(), &mut unmatched);
            branches.merge(Flows::next(unmatched));
        }
        prefix.merge(branches);
        Ok(prefix)
    }

    pub(super) fn control_result_usage(
        &self,
        expression: ExpressionId,
    ) -> Result<ExpressionUse, OwnershipCheckingError> {
        let expression = self.unit_expression(expression);
        let ty = self.typed.expression_type(expression).ok_or(
            OwnershipCheckingError::InvalidUnitArgumentType {
                source_unit: expression.source_unit().index(),
                expression: expression.expression().index(),
            },
        )?;
        if self.typed.is_diagnostic_error_type(ty) {
            return Ok(ExpressionUse::Read);
        }
        match self.typed.copyability(ty) {
            Copyability::MoveOnly => Ok(ExpressionUse::Consume {
                parameter_span: None,
            }),
            Copyability::Copyable => Ok(ExpressionUse::Read),
            Copyability::Error if self.typed.copyability_error_is_diagnostic(ty) => {
                Ok(ExpressionUse::Read)
            }
            Copyability::Unknown | Copyability::Error => {
                Err(OwnershipCheckingError::InvalidUnitArgumentType {
                    source_unit: expression.source_unit().index(),
                    expression: expression.expression().index(),
                })
            }
        }
    }

    /// Check escaping values without classifying ordinary control tails as factory returns.
    pub(super) fn check_escaping_expression(
        &mut self,
        expression: ExpressionId,
        state: State,
        usage: ExpressionUse,
    ) -> Result<Flows, OwnershipCheckingError> {
        match self
            .parsed
            .ast()
            .expressions()
            .get(expression)?
            .payload()
            .clone()
        {
            Expression::Group { expression } => {
                self.check_escaping_expression(expression, state, usage)
            }
            Expression::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => self.check_if(
                expression,
                condition,
                (then_branch, else_branch),
                state,
                usage,
                true,
            ),
            Expression::When {
                subject, entries, ..
            } => self.check_when(expression, subject, &entries, state, usage, true),
            Expression::Binary {
                left,
                operator: BinaryOperator::Elvis,
                right,
                ..
            } => {
                let diagnostic_count = self.diagnostics.len();
                self.reject_borrowed_closure_escape(left, &state)?;
                self.reject_borrowed_closure_escape(right, &state)?;
                if self.diagnostics.len() != diagnostic_count {
                    self.check_expression(expression, state, usage)
                } else {
                    self.check_expression_with_escape(expression, state, usage, true)
                }
            }
            Expression::NonNullAssert { .. } => {
                self.check_expression_with_escape(expression, state, usage, true)
            }
            _ => {
                let diagnostics = self.diagnostics.len();
                self.reject_borrowed_closure_escape(expression, &state)?;
                // Keep traversing an already-rejected value for diagnostics, but
                // do not perform its rejected ownership transfer as well.
                let usage = if self.diagnostics.len() != diagnostics
                    && matches!(usage, ExpressionUse::Consume { .. })
                {
                    ExpressionUse::Read
                } else {
                    usage
                };
                let flows = self.check_expression(expression, state, usage)?;
                if self.diagnostics.len() == diagnostics
                    && let Some(next) = &flows.next
                {
                    self.reject_result_escape_witness(expression, next)?;
                }
                Ok(flows)
            }
        }
    }

    pub(super) fn check_control_body(
        &mut self,
        statement: StatementId,
        state: State,
        usage: ExpressionUse,
        escaping: bool,
    ) -> Result<Flows, OwnershipCheckingError> {
        let payload = self
            .parsed
            .ast()
            .statements()
            .get(statement)?
            .payload()
            .clone();
        let elements = match payload {
            Statement::ControlBody { elements } | Statement::LambdaBody { elements } => elements,
            Statement::Expression { expression } => {
                return if escaping {
                    self.check_escaping_expression(expression, state, usage)
                } else {
                    self.check_expression(expression, state, usage)
                };
            }
            _ => return self.check_statement(statement, state),
        };
        if !escaping && usage == ExpressionUse::Read && self.no_carry_arm_scope(statement) {
            return self.check_borrow_scope(statement, &elements, state);
        }
        let parents = state
            .borrow_bindings
            .keys()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        let Some((&tail, prefix)) = elements.split_last() else {
            return Ok(Flows::next(state));
        };
        let locals = self.scope_locals(&elements)?;
        let mut flows = self.check_element_prefix(&elements, prefix.len(), state)?;
        let Some(next) = flows.next.take() else {
            self.check_scope_exit_loans(&locals, None, &mut flows)?;
            self.restore_borrow_scope(&parents, &mut flows);
            return Ok(flows);
        };
        let tail_payload = self.parsed.ast().statements().get(tail)?.payload().clone();
        let tail_expression = match tail_payload {
            Statement::Expression { expression } => Some(expression),
            _ => None,
        };
        let diagnostic_count = self.diagnostics.len();
        let tail_flows = match tail_payload {
            Statement::Expression { expression } => {
                if escaping {
                    self.check_escaping_expression(expression, next, usage)?
                } else {
                    self.check_expression(expression, next, usage)?
                }
            }
            _ => self.check_statement(tail, next)?,
        };
        flows.merge(tail_flows);
        if !escaping || self.diagnostics.len() == diagnostic_count {
            self.check_scope_exit_loans(&locals, tail_expression, &mut flows)?;
        }
        self.restore_borrow_scope(&parents, &mut flows);
        Ok(flows)
    }
}
