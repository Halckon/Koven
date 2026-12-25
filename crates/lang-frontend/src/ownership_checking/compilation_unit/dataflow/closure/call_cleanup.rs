//! Synchronous closure retirement from the actual pending-call state.
use super::*;

impl Checker<'_> {
    // Origins keep inner captures live. A named concrete MoveOnly callee also
    // needs its own storage to remain valid while later operands evaluate.
    fn holds_concrete_move_callee(
        &self,
        call: UnitExpressionId,
        symbol: UnitSymbolId,
        origins: &BTreeSet<UnitExpressionId>,
        state: &State,
    ) -> bool {
        // Different concrete formations may feed this same storage. The
        // argument must preserve the binding regardless of the branch selected.
        !origins.is_empty()
            && origins
                .iter()
                .all(|lambda| self.capture_index.contains_lambda(*lambda))
            && state.closures.get(&symbol) == Some(origins)
            && self.typed.call(call).is_some_and(|descriptor| {
                descriptor.target() == crate::type_checking::UnitCallTarget::FunctionValue
            })
            && self
                .typed
                .symbol_type(symbol)
                .is_some_and(|ty| self.typed.copyability(ty) == Copyability::MoveOnly)
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn hold_call_closure(
        &mut self,
        call: UnitExpressionId,
        operand: ExpressionId,
        is_callee: bool,
        flows: &mut Flows,
    ) -> Result<(), OwnershipCheckingError> {
        if let Some(state) = &mut flows.next {
            let origins = self.closure_origins(operand, state)?;
            if !origins.is_empty() {
                let mut exclusive = false;
                if !self.capture_index.roots.is_empty() {
                    let environments = state.closure_tree(origins.iter().copied());
                    exclusive = environments
                        .iter()
                        .any(|lambda| self.capture_index.roots.contains_key(lambda));
                    if exclusive {
                        let operand = self.unit_expression(operand);
                        self.call_capture_sources
                            .entry((call, operand))
                            .or_default()
                            .extend(environments.iter().flat_map(|lambda| {
                                self.capture_index
                                    .borrowed_sources
                                    .get(lambda)
                                    .into_iter()
                                    .flatten()
                                    .copied()
                            }));
                    }
                }
                if exclusive
                    && self.allowed_borrow_call == Some(call.expression())
                    && self.borrowed_call_source(call.expression()) == Some(operand)
                {
                    self.emit_borrow_binding_diagnostic(
                        crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                        "borrow result cannot yet retain an exclusive closure environment",
                        self.parsed.ast().expressions().get(operand)?.span(),
                    )?;
                }
                if is_callee
                    && let Some(symbol) = self.expression_root_symbol(operand)?
                    && (exclusive || self.holds_concrete_move_callee(call, symbol, &origins, state))
                {
                    state.loans.push(ActiveLoan {
                        owner: ActiveLoanOwner::Call(call),
                        target: ActiveLoanTarget::Place(UnitOwnershipPlace::new(
                            symbol,
                            Vec::new(),
                        )),
                        kind: LoanKind::Shared,
                        reserved: false,
                        origin: self.parsed.ast().expressions().get(operand)?.span(),
                    });
                }
                state
                    .pending_closure_calls
                    .entry(call)
                    .or_default()
                    .extend(origins);
                #[cfg(test)]
                super::super::closure_lifecycle_probe::record("held", call, state);

                if is_callee {
                    self.observe_marker_indirect_hold(call, operand, state)?;
                }
            }
        }
        Ok(())
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn finish_call_closures(
        &mut self,
        call: UnitExpressionId,
        flows: &mut Flows,
        computed: Option<&super::super::computed_callee::Site>,
    ) {
        if let Some(chosen) = self
            .test_state
            .selected_owned_loop
            .as_deref_mut()
            .filter(|c| c.terminal(call))
        {
            chosen.flow(
                super::super::drop_planner::finite_selected_loop_plan::Stage::BeforeTerminal,
                flows,
            );
        }
        let control = self
            .guarded_capture_site
            .filter(|site| site.call == call)
            .map(|site| site.control);
        let mut watch = control.and_then(|control| {
            self.guarded_capture_inputs
                .get(&control)?
                .as_ref()?
                .watch(flow_normal(flows)?, call)
        });
        let pair_snapshot = self
            .callback_prefix
            .map
            .get(&call)
            .and_then(Option::as_ref)
            .cloned();
        let selected = pair_snapshot.as_ref();
        let mut retired = [0usize; 2];
        let mut nested_watch = self.start_nested_choice_retirement(call, flows);
        let mut replace_watch = self.replacement_choice.before_call(call, flows);
        let mut alias_watch = self.start_conditional_alias_retirement(call, flows);
        let mut computed_watch = computed.and_then(|site| site.watch(flow_normal(flows)?));
        for (state, normal) in flows.tagged_states_mut() {
            let Some(state) = state else { continue };
            #[cfg(test)]
            super::super::closure_lifecycle_probe::record("before_finish", call, state);

            if normal {
                self.observe_marker_indirect_finish(call, true, state);
            }
            if let Some(origins) = state.pending_closure_calls.remove(&call) {
                for origin in origins {
                    self.release_unheld_closure_with(origin, &BTreeSet::new(), state, |loan| {
                        if normal && let Some(pair) = selected {
                            for (index, arm) in pair.arms.iter().enumerate() {
                                if loan == &arm.capture {
                                    retired[index] += 1;
                                }
                            }
                        }
                        if normal && let Some(watch) = &mut nested_watch {
                            watch.removed(loan);
                        }
                        if normal && let Some(watch) = &mut replace_watch {
                            watch.removed(loan);
                        }
                        if normal && let Some(watch) = &mut alias_watch {
                            watch.removed(loan);
                        }
                        if normal && let Some(watch) = &mut computed_watch {
                            watch.removed(loan);
                        }
                        if normal && let Some(watch) = &mut watch {
                            watch.removed(loan);
                        }
                    });
                }
            }
            #[cfg(test)]
            super::super::closure_lifecycle_probe::record("after_finish", call, state);

            if normal {
                self.observe_marker_indirect_finish(call, false, state);
            }
        }
        // Each alternative must actually leave the abstract pending set.
        // A closure kept by an alias cannot use this immediate-retirement lane.
        if let Some(pair) = selected
            && (retired != [1, 1]
                || !flows.next.as_ref().is_some_and(|state| {
                    !state.pending_closure_calls.contains_key(&call)
                        && pair.arms.iter().all(|arm| {
                            !state.moved.contains_key(&arm.source)
                                && !state.loans.iter().any(|loan| {
                                    loan.owner
                                        == super::super::ActiveLoanOwner::Closure(arm.formation)
                                })
                        })
                }))
        {
            self.callback_prefix.map.insert(call, None);
        }
        self.finish_nested_choice_retirement(call, nested_watch, flows);
        self.finish_conditional_alias_retirement(call, alias_watch, flows);
        self.replacement_choice
            .after_call(call, replace_watch, flows);
        if let Some(site) = computed {
            let retirement =
                computed_watch.and_then(|watch| site.finish(watch, flow_normal(flows)?));
            self.computed_callee_retirements
                .entry(call)
                .and_modify(|previous| {
                    if previous.as_ref() != retirement.as_ref() {
                        *previous = None;
                    }
                })
                .or_insert(retirement);
        }
        if let Some(control) = control
            && let Some(Some(pair)) = self.guarded_capture_inputs.get_mut(&control)
        {
            pair.retirement = watch.and_then(|watch| pair.finish(watch, flow_normal(flows)?));
        }
        if let Some(chosen) = self
            .test_state
            .selected_owned_loop
            .as_deref_mut()
            .filter(|c| c.terminal(call))
        {
            chosen.flow(
                super::super::drop_planner::finite_selected_loop_plan::Stage::AfterTerminal,
                flows,
            );
        }
    }
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn release_last_closure_use(
        &self,
        expression: ExpressionId,
        flows: &mut Flows,
    ) -> Result<(), OwnershipCheckingError> {
        if let Some(symbol) = self.expression_root_symbol(expression)? {
            if self.expression_live_after[expression.index()].contains(&symbol) {
                return Ok(());
            }
            for state in flows.states_mut() {
                // `borrow () -> T from f` 的结果指向 f 的环境：f 不再按名使用，
                // 不等于它捕获的 loan 已经结束（Guide 07）。独占环境的借用结果已由
                // `hold_call_closure` 以 L0164 拒绝；被拒绝的结果不接管 loan，避免级联 L0135。
                if state.closures.get(&symbol).is_some_and(|origins| {
                    !self.has_exclusive_capture(state, origins.iter().copied())
                }) && Self::closure_binding_is_borrowed(symbol, state)
                {
                    state.borrowed_closures.insert(symbol);
                } else {
                    self.release_closure(symbol, state);
                }
            }
        } else {
            for state in flows.states_mut() {
                // The completed argument owns its actual result, including a consumed branch-local tail.
                let temporaries = self.closure_origins(expression, state)?;
                for closure in temporaries {
                    self.release_unheld_closure(closure, &BTreeSet::new(), state);
                }
            }
        }
        Ok(())
    }
}

impl Checker<'_> {
    fn closure_binding_is_borrowed(symbol: UnitSymbolId, state: &State) -> bool {
        state.loans.iter().any(|loan| {
            matches!(
                loan.owner,
                ActiveLoanOwner::Call(_) | ActiveLoanOwner::BorrowBinding(_)
            ) && matches!(&loan.target, ActiveLoanTarget::Place(place) if place.root() == symbol)
        })
    }

    /// 释放借用已经结束的闭包环境；调用返回、语句结束和借用作用域退出时各检查一次。
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn release_unborrowed_closures(
        &self,
        flows: &mut Flows,
    ) {
        for state in flows.states_mut() {
            let ended = state
                .borrowed_closures
                .iter()
                .copied()
                .filter(|&symbol| !Self::closure_binding_is_borrowed(symbol, state))
                .collect::<Vec<_>>();
            for symbol in ended {
                state.borrowed_closures.remove(&symbol);
                self.release_closure(symbol, state);
            }
        }
    }
}

fn flow_normal(flows: &Flows) -> Option<&State> {
    if flows.breaks.is_some() || flows.continues.is_some() {
        return None;
    }
    flows.next.as_ref()
}
