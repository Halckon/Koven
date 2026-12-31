//! Typed call ownership, argument handoff and completed loan facts.
use super::*;

impl Checker<'_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn check_call_inner(
        &mut self,
        id: ExpressionId,
        // SPEC-0973：顺序容器 `in` 的二元节点没有 callee，操作数即按源码顺序的实参。
        callee: Option<ExpressionId>,
        arguments: &[crate::parser::CallArgument],
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        if arguments.len() == 3 {
            self.consider_mixed_range_return(id, &state);
        }
        let diagnostic_count = self.diagnostics.len();
        let call_loan_start = self.loans.len();
        let call = self.unit_expression(id);
        let contracts = self
            .contracts_by_call
            .get(&call)
            .cloned()
            .unwrap_or_default();
        let receiver_contract = self.receiver_contracts_by_call.get(&call).copied();
        let guarded = arguments
            .first()
            .and_then(|arg| self.imported_member_guard(id, arg.value));
        let rewind = guarded.map(|_| {
            (
                self.loans.len(),
                self.receiver_facts.len(),
                self.value_deliveries.len(),
            )
        });
        let mut staged_use = None;
        let mut staged_receiver = None;
        let mut staged_map_receiver = None;
        let mut observed_guard = None;
        let mut pending_box_shared_argument = None;
        let mut pending_pair =
            super::super::range_construction::PendingDirectRangePair::begin(self, call);
        let mut pending_mixed =
            super::super::range_construction::PendingMixedRangePair::begin(self, call);
        if !contracts.is_empty() && contracts.len() != arguments.len() {
            return Err(OwnershipCheckingError::InvalidUnitCall {
                source_unit: self.source_unit.index(),
                expression: id.index(),
            });
        }
        let prior_callback = self.begin_callback_prefix(call, arguments);
        let prior_named = match callee {
            Some(callee) => self.begin_named_callable_prefix(call, callee, arguments, &state),
            None => self.named_callable_prefix.take(),
        };
        let mut receiver_expression = None;
        let consume = self.typed.map_consume(call).is_some();
        let mut receiver_admitted = true;
        let mut computed = None;
        let mut flows = if let Some(contract) = receiver_contract {
            match contract.source() {
                crate::type_checking::UnitCallReceiverOrigin::Expression(receiver) => {
                    if receiver.source_unit() != self.source_unit {
                        return Err(OwnershipCheckingError::InvalidUnitCall {
                            source_unit: self.source_unit.index(),
                            expression: id.index(),
                        });
                    }
                    receiver_expression = Some(receiver.expression());
                    let usage = match contract.kind() {
                        UnitCallArgumentOwnershipKind::Value
                            if self.expression_is_this(receiver.expression())? =>
                        {
                            ExpressionUse::Place {
                                parameter_span: contract.declaration_span(),
                            }
                        }
                        UnitCallArgumentOwnershipKind::Value => ExpressionUse::Consume {
                            parameter_span: contract.declaration_span(),
                        },
                        UnitCallArgumentOwnershipKind::SharedLoan
                        | UnitCallArgumentOwnershipKind::ExclusiveLoan => ExpressionUse::Place {
                            parameter_span: contract.declaration_span(),
                        },
                    };
                    let previous = self.allowed_borrow_call;
                    let range = (contract.kind() == UnitCallArgumentOwnershipKind::SharedLoan)
                        .then(|| {
                            crate::ownership_checking::borrow_result::borrow_result_call(
                                self.parsed,
                                receiver.expression(),
                                |actual| self.range_expression_is_proven(actual),
                            )
                        })
                        .flatten();
                    let map_receiver = self.map_member_receiver_candidate(
                        id,
                        receiver.expression(),
                        contract,
                        arguments,
                    );
                    if let Some(actual) = range {
                        self.allowed_borrow_call = Some(actual);
                    } else if map_receiver.is_some() {
                        self.allowed_borrow_call = Some(receiver.expression());
                    }
                    let loan_start = self.loans.len();
                    let checked = if consume {
                        self.check_map_consume_receiver(receiver.expression(), state)
                            .map(|(flows, admitted)| {
                                receiver_admitted = admitted;
                                flows
                            })
                    } else {
                        self.check_expression(receiver.expression(), state, usage)
                    };
                    self.allowed_borrow_call = previous;
                    let mut flows = checked?;
                    if let Some(actual) = range
                        && self.diagnostics.len() == diagnostic_count
                        && flows.next.is_some()
                        && let Some(handoff) = self.record_range_use(
                            actual,
                            crate::ownership_checking::RangeUseSite::Call(call),
                            loan_start,
                        )
                    {
                        handoff.continue_to(super::super::ActiveLoanOwner::Call(call), &mut flows);
                    }
                    if let Some(candidate) = map_receiver
                        && self.diagnostics.len() == diagnostic_count
                        && let Some(next) = flows.next.as_mut()
                    {
                        staged_map_receiver =
                            self.stage_map_member_receiver(candidate, loan_start, next);
                        if staged_map_receiver.is_none() {
                            self.emit_borrow_binding_diagnostic(
                                crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                                "Map receiver continuation has no exact current Shared slot source",
                                contract.receiver_span(),
                            )?;
                        }
                    }
                    flows
                }
                crate::type_checking::UnitCallReceiverOrigin::ImplicitThis(_) => Flows::next(state),
            }
        } else {
            if let Some(callee) = callee {
                let site = arguments
                    .is_empty()
                    .then(|| self.computed_call_site(call, callee))
                    .flatten();
                let (flows, site) = self.check_computed_callee(site, callee, state)?;
                computed = site;
                flows
            } else {
                Flows::next(state)
            }
        };
        let safe_null_branch = if let Some(callee) = callee
            && let Expression::Member {
                receiver,
                safe: true,
                ..
            } = self.parsed.ast().expressions().get(callee)?.payload()
            && self
                .typed
                .expression_type(self.unit_expression(*receiver))
                .and_then(|ty| self.typed.types().get(ty))
                .is_some_and(|kind| matches!(kind, crate::type_checking::UnitTypeKind::Nullable(_)))
        {
            flows.next.clone()
        } else {
            None
        };
        let mut normal_member = None;
        if receiver_admitted
            && staged_map_receiver.is_none()
            && self.diagnostics.len() == diagnostic_count
            && let (Some(contract), Some(next)) = (receiver_contract, flows.next.as_mut())
        {
            let first_receiver = self.receiver_facts.len();
            self.apply_receiver_contract(contract, next)?;
            normal_member = self.normal_member_receiver(id, arguments, first_receiver, next);
        }
        if let Some(operand) =
            receiver_expression.or(callee.filter(|_| receiver_contract.is_none()))
        {
            self.hold_call_closure(call, operand, receiver_contract.is_none(), &mut flows)?;
        }
        for (index, argument) in arguments.iter().enumerate() {
            let contract = contracts.get(index).copied();
            let typed_box = self
                .typed
                .typed_box_shared_call(call)
                .is_some_and(|(_, operand)| operand == self.unit_expression(argument.value));
            if let Some(contract) = contract
                && contract.argument() != self.unit_expression(argument.value)
            {
                return Err(OwnershipCheckingError::InvalidUnitCallArgument {
                    source_unit: self.source_unit.index(),
                    expression: id.index(),
                    argument: index,
                });
            }
            let copy_to_nullable =
                contract.is_some_and(|contract| self.copy_to_nullable_borrow(contract));
            let usage = match contract.map(UnitCallArgumentOwnershipContract::kind) {
                Some(UnitCallArgumentOwnershipKind::SharedLoan) if copy_to_nullable => {
                    ExpressionUse::Read
                }
                Some(UnitCallArgumentOwnershipKind::Value) => ExpressionUse::Consume {
                    parameter_span: contract.and_then(|contract| contract.parameter_span()),
                },
                Some(
                    UnitCallArgumentOwnershipKind::SharedLoan
                    | UnitCallArgumentOwnershipKind::ExclusiveLoan,
                ) => ExpressionUse::Place {
                    parameter_span: contract.and_then(|contract| contract.parameter_span()),
                },
                None => ExpressionUse::Read,
            };
            let diagnostic_count = self.diagnostics.len();
            let escaping = contract.is_some_and(|contract| {
                contract.kind() == UnitCallArgumentOwnershipKind::Value
                    && !contract.crosses_thread()
            });
            if escaping && let Some(next) = flows.next.as_ref() {
                self.reject_borrowed_closure_escape(argument.value, next)?;
            }
            let previous = self.allowed_borrow_call;
            let range = contract
                .filter(|c| {
                    c.kind() == UnitCallArgumentOwnershipKind::SharedLoan && !c.crosses_thread()
                })
                .and_then(|_| {
                    crate::ownership_checking::borrow_result::borrow_result_call(
                        self.parsed,
                        argument.value,
                        |actual| self.range_expression_is_proven(actual),
                    )
                });
            let borrow_call = contract
                .filter(|contract| {
                    contract.kind() == UnitCallArgumentOwnershipKind::SharedLoan
                        && !contract.crosses_thread()
                })
                .and_then(|contract| {
                    self.borrow_call_argument(
                        id,
                        argument.value,
                        contract.parameter_type(),
                        normal_member.is_some(),
                    )
                });
            let inline_source = self.inline_range_argument(id, argument.value);
            let loan_start = self.loans.len();
            let previous_inline = range
                .and_then(|carrier| self.inline_range_scope(id, argument.value, carrier))
                .map(|scope| self.inline_range.replace(scope));
            if inline_source {
                self.allowed_borrow_call = Some(argument.value);
            } else if let Some((expression, _)) = borrow_call {
                self.allowed_borrow_call = Some(expression);
            } else if let Some(actual) = range {
                self.allowed_borrow_call = Some(actual);
            }
            let escaping_elvis = escaping && {
                let mut actual = argument.value;
                loop {
                    match self.parsed.ast().expressions().get(actual)?.payload() {
                        Expression::Group { expression } => actual = *expression,
                        Expression::Binary {
                            operator: crate::parser::BinaryOperator::Elvis,
                            ..
                        } => break true,
                        _ => break false,
                    }
                }
            };
            if escaping_elvis && self.diagnostics.len() == diagnostic_count {
                if let Some(next) = flows.next.take() {
                    flows.merge(self.check_escaping_expression(argument.value, next, usage)?);
                }
            } else {
                let member_guard =
                    guarded
                        .filter(|guard| guard.control == argument.value)
                        .map(|guard| {
                            (
                                self.unit_expression(guard.control),
                                self.unit_expression(guard.condition),
                            )
                        });
                let pair_guard = pending_pair
                    .as_ref()
                    .and_then(|pair| pair.guard_for(argument.value));
                let mixed_guard = pending_mixed
                    .as_ref()
                    .and_then(|mixed| mixed.guard_for(argument.value));
                if let Some((control, condition)) = member_guard.or(pair_guard).or(mixed_guard) {
                    let actual = self.with_exact_guard(control, condition, |checker| {
                        checker.chain_expression(flows, argument.value, usage)
                    });
                    self.allowed_borrow_call = previous;
                    let (next, proof) = actual?;
                    flows = next;
                    if member_guard.is_some() {
                        observed_guard = proof
                            .filter(|proof| proof.proves(condition))
                            .map(|_| condition);
                    } else if let Some(pair) = pending_pair.as_mut() {
                        pair.proof = proof;
                    } else if let Some(mixed) = pending_mixed.as_mut() {
                        mixed.proof = proof;
                    }
                } else {
                    flows = self.chain_expression(flows, argument.value, usage)?;
                }
            }
            self.allowed_borrow_call = previous;
            let mut pending_range_member = None;
            if let Some(actual) = range
                && self.diagnostics.len() == diagnostic_count
                && flows.next.is_some()
            {
                let site = crate::ownership_checking::RangeUseSite::Call(call);
                if self.requires_private_range_member(call, index, actual)
                    || pending_mixed
                        .as_ref()
                        .is_some_and(|mixed| mixed.stage_right(self, index, actual))
                {
                    if let Some((row, handoff)) = self.stage_range_use(actual, site, loan_start) {
                        handoff.continue_to(super::super::ActiveLoanOwner::Call(call), &mut flows);
                        pending_range_member =
                            Some(super::super::range_construction::PendingRangeMember::new(
                                row, loan_start,
                            ));
                    } else {
                        self.emit_borrow_binding_diagnostic(
                            crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                            "paired Range argument has no exact current source use",
                            argument.span,
                        )?;
                    }
                } else if let Some(handoff) = self.record_range_use(actual, site, loan_start) {
                    handoff.continue_to(super::super::ActiveLoanOwner::Call(call), &mut flows);
                }
            }
            if let Some(previous) = previous_inline {
                self.inline_range = previous;
            }
            if inline_source && self.diagnostics.len() == diagnostic_count {
                self.record_inline_range_source(id, argument.value, loan_start, &mut flows)?;
            }
            if self.diagnostics.len() == diagnostic_count
                && let Some((expression, copies)) = borrow_call
            {
                if (guarded.is_some() || pending_mixed.is_some()) && index == 0 {
                    staged_use = self.stage_borrow_call_use(
                        id,
                        argument.value,
                        expression,
                        copies,
                        loan_start,
                        &mut flows,
                    )?;
                } else {
                    self.record_borrow_call_use(
                        id,
                        argument.value,
                        expression,
                        copies,
                        loan_start,
                        &mut flows,
                    )?;
                }
            }
            let operand = self.unit_expression(argument.value);
            if self.is_nothing_expression(operand) {
                flows.next = None;
                continue;
            }
            if flows.next.is_some() {
                self.completed_arguments.insert(operand);
            }
            if (typed_box || contract.is_none())
                && self.diagnostics.len() == diagnostic_count
                && let Some(next) = flows.next.as_mut()
            {
                pending_box_shared_argument =
                    self.hold_deferred_box_argument(call, operand, next)?;
                if typed_box
                    && pending_box_shared_argument.is_none()
                    && self.diagnostics.len() == diagnostic_count
                {
                    self.emit_borrow_binding_diagnostic(
                        crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                        "Box payload borrow requires a stable, live backing field",
                        argument.span,
                    )?;
                }
            }
            if !typed_box
                && self.diagnostics.len() == diagnostic_count
                && let (Some(contract), Some(next)) = (contract, flows.next.as_mut())
            {
                if contract.crosses_thread() {
                    self.check_cross_thread_delivery(argument.value, next)?;
                } else if escaping {
                    self.reject_borrowed_closure_escape(argument.value, next)?;
                    if self.diagnostics.len() == diagnostic_count {
                        self.reject_result_escape_witness(argument.value, next)?;
                    }
                }
                if self.diagnostics.len() == diagnostic_count {
                    #[cfg(any(test, feature = "loan-observation-test-support"))]
                    let acquired = self.research_body_acquiring(id, argument.value, next);
                    if let Some(member) = pending_range_member {
                        self.acquire_pending_range_member(
                            contract,
                            copy_to_nullable,
                            next,
                            member,
                            (pending_pair.as_mut(), pending_mixed.as_mut()),
                            index,
                        )?;
                    } else if let Some(staged) = staged_use.as_ref().filter(|_| index == 0) {
                        self.apply_contract_with_member_child(
                            contract,
                            copy_to_nullable,
                            next,
                            Some(staged),
                        )?;
                    } else {
                        self.apply_contract(contract, copy_to_nullable, next)?;
                    }
                    if self.diagnostics.len() == diagnostic_count {
                        self.capture_conditional_left(call, loan_start, index);
                    }
                    if self.diagnostics.len() == diagnostic_count
                        && let (Some(receiver), Some((_, false))) =
                            (normal_member.take(), borrow_call)
                    {
                        if self
                            .imported_member_return_candidate(id, argument.value)
                            .is_some()
                            && !self.accepts_imported_member_prefix(
                                id,
                                argument.value,
                                &receiver,
                                loan_start,
                                next,
                            )
                        {
                            self.emit_borrow_binding_diagnostic(
                                crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                                "member argument return prefix has no exact live transport",
                                contract.argument_span(),
                            )?;
                        } else if guarded.is_some() && index == 0 {
                            staged_receiver = Some(receiver);
                        } else {
                            self.normal_member_receivers
                                .entry((call, operand))
                                .and_modify(|previous| *previous = None)
                                .or_insert(Some(receiver));
                        }
                    }
                    #[cfg(any(test, feature = "loan-observation-test-support"))]
                    self.research_body_acquired(acquired, Some(next));
                }
            }
            self.hold_call_closure(call, argument.value, false, &mut flows)?;
        }
        if let Some(next) = flows.next.as_mut() {
            self.activate_receiver(call, next)?;
        }
        if self.diagnostics.len() == diagnostic_count
            && let Some(next) = flows.next.as_ref()
        {
            self.record_ownership_primitive(id, arguments, next)?;
        }
        // A freshly checked Map source has only this call's contiguous receipt
        // window; never scan earlier Unit loans for its current identity.
        let source_origin = if self.allowed_borrow_call == Some(id)
            && let Some(map) = self.map_receiver_requires.get(&call)
        {
            map.and_then(|map| {
                let mut rows = self
                    .loans
                    .get(call_loan_start..)?
                    .iter()
                    .filter(|fact| fact.call() == call && fact.argument() == map.receiver());
                let row = rows.next()?;
                rows.next().is_none().then_some(row.begin_span())
            })
        } else {
            (self.allowed_borrow_call == Some(id))
                .then(|| self.borrowed_call_source(id))
                .flatten()
                .and_then(|argument| {
                    let argument = self.unit_expression(argument);
                    self.loans
                        .iter()
                        .find(|fact| fact.call() == call && fact.argument() == argument)
                        .map(|fact| fact.begin_span())
                })
        };
        let inline_upstream = self.inline_range_loan(id).map(|loan| loan.begin);
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        let consumer_return = self.research_prepare_consumer(id, &flows);
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        let body_return = self.research_body_prepare_return(id, &flows);
        let no_carry_return = self.no_carry_prepare(id, &flows);
        self.finish_callback_prefix(
            call,
            prior_callback,
            &flows,
            self.diagnostics.len() == diagnostic_count,
        );
        let pending_box_shared_argument = pending_box_shared_argument.filter(|fact| {
            flows.next.as_ref().is_some_and(|next| {
                let mut loans = next
                    .loans
                    .iter()
                    .filter(|loan| loan.owner == super::super::ActiveLoanOwner::Call(call));
                loans.next().is_some_and(|loan| {
                    loan.kind == super::super::LoanKind::Shared
                        && !loan.reserved
                        && matches!(&loan.target, super::super::ActiveLoanTarget::Place(place)
                            if place == fact.backing())
                }) && loans.next().is_none()
            })
        });
        // Only a completed call can deliver a borrowed result. Prefix jumps never
        // create that result, even when another branch of the same operand completes.
        for (flow, completes) in flows.tagged_states_mut() {
            if let Some(state) = flow {
                let alias_view = completes
                    .then(|| self.alias_view_at_dispatch(call, state))
                    .flatten();
                let retained_scalar = completes
                    .then(|| self.retained_scalar_at_dispatch(call, state))
                    .flatten();
                #[cfg(test)]
                let before = super::super::tests::borrow_binding_origin_probe::before(
                    &state.loans,
                    super::super::ActiveLoanOwner::Call(call),
                );
                let nested_upstream = completes
                    .then(|| self.capture_nested_return_upstream(call, state))
                    .flatten();
                state.loans.retain(|loan| {
                    loan.owner != super::super::ActiveLoanOwner::Call(call)
                        || completes
                            && (source_origin == Some(loan.origin)
                                || inline_upstream == Some(loan.origin)
                                || nested_upstream == Some(loan.origin))
                });
                if completes {
                    self.close_alias_view(call, alias_view, state);
                    self.close_retained_scalar(call, retained_scalar, state);
                }
                #[cfg(test)]
                if completes {
                    super::super::tests::borrow_binding_origin_probe::after_call(
                        before,
                        &state.loans,
                    );
                }
            }
        }
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        let consumer_return = self.research_release_consumer(consumer_return, &flows);
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        let body_return = self.research_body_release_return(body_return, &flows);
        let no_carry_return = self.no_carry_released(no_carry_return, &flows);
        for expression in receiver_expression
            .into_iter()
            .chain(callee.filter(|_| receiver_contract.is_none()))
            .chain(arguments.iter().map(|argument| argument.value))
        {
            self.release_last_closure_use(expression, &mut flows)?;
        }
        self.release_unborrowed_closures(&mut flows);
        #[cfg(test)]
        let before = super::super::tests::selected_capture_probe::call_input(&flows);
        self.finish_named_callable_prefix(
            call,
            prior_named,
            &flows,
            self.diagnostics.len() == diagnostic_count,
        );
        let computed = computed.filter(|_| self.diagnostics.len() == diagnostic_count);
        self.finish_call_closures(call, &mut flows, computed.as_ref());
        #[cfg(test)]
        super::super::tests::selected_capture_probe::call_return(call, before, &flows);
        let mut guard_rejected = false;
        if let Some(mixed) = pending_mixed {
            guard_rejected |= !mixed.settle(
                self,
                staged_use.take(),
                arguments,
                flows.next.is_some(),
                diagnostic_count,
            )?;
        }
        if let Some((loan_start, receiver_start, delivery_start)) = rewind {
            let first = self.unit_expression(arguments[0].value);
            if self.diagnostics.len() == diagnostic_count
                && flows.next.is_some()
                && let (Some(staged), Some(receiver), Some(condition)) =
                    (staged_use, staged_receiver, observed_guard)
                && !self.normal_member_receivers.contains_key(&(call, first))
                && !self.return_borrow_candidates.contains_key(&(call, first))
                && !self.member_return_guards.contains_key(&(call, first))
            {
                staged.publish(self);
                self.normal_member_receivers
                    .insert((call, first), Some(receiver));
                self.member_return_guards.insert((call, first), condition);
            } else {
                guard_rejected = true;
                // This exact frame has only the member call and the immediately
                // nested producer; no unrelated callback or sibling is replayed.
                self.entered_calls.remove(&call);
                self.entered_calls.remove(&first);
                self.call_dispatch.remove(&first);
                for argument in arguments {
                    self.completed_arguments
                        .remove(&self.unit_expression(argument.value));
                }
                if let Some(source) = self.borrowed_call_source(first.expression()) {
                    self.completed_arguments
                        .remove(&self.unit_expression(source));
                }
                self.loans.truncate(loan_start);
                self.receiver_facts.truncate(receiver_start);
                self.value_deliveries.truncate(delivery_start);
                if self.diagnostics.len() == diagnostic_count {
                    let span = self
                        .parsed
                        .ast()
                        .expressions()
                        .get(first.expression())?
                        .span();
                    self.emit_borrow_binding_diagnostic(
                        crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                        "member guard custody is not proven on both exits",
                        span,
                    )?;
                }
            }
        }
        if let Some(pair) = pending_pair {
            guard_rejected |=
                !pair.settle(self, arguments, flows.next.is_some(), diagnostic_count)?;
        }
        if !guard_rejected {
            *self.call_dispatch.entry(call).or_default() |= flows.next.is_some();
        }
        if self.is_nothing_expression(call) {
            flows.next = None;
        }
        if let Some(null_state) = safe_null_branch {
            flows.merge(Flows::next(null_state));
        }
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        self.research_complete_consumer(consumer_return, &flows);
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        self.research_body_complete_return(body_return, &flows);
        self.no_carry_complete(no_carry_return, &flows);
        if !self.constant_control
            && !guard_rejected
            && self.diagnostics.len() == diagnostic_count
            && let Some(next) = flows.next.as_ref()
        {
            let completed = pending_box_shared_argument.filter(|_| {
                next.loans
                    .iter()
                    .all(|loan| loan.owner != super::super::ActiveLoanOwner::Call(call))
            });
            let completed_now = completed.is_some();
            if let Some(fact) = completed {
                self.box_shared_arguments
                    .entry(call)
                    .and_modify(|old| {
                        if old.as_ref() != Some(&fact) {
                            *old = None;
                        }
                    })
                    .or_insert(Some(fact));
            }
            if self.typed.typed_box_shared_call(call).is_some()
                && (!completed_now
                    || self
                        .box_shared_arguments
                        .get(&call)
                        .and_then(Option::as_ref)
                        .is_none())
            {
                self.emit_borrow_binding_diagnostic(
                    crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                    "Box payload borrow needs one completed shared loan on this call edge",
                    self.parsed.ast().expressions().get(id)?.span(),
                )?;
            }
        }
        // Publish both receipts only after the actual call and its operands
        // have completed normally, after all diagnostic/guard checks and release.
        if let Some(staged) = staged_map_receiver {
            if !guard_rejected
                && self.diagnostics.len() == diagnostic_count
                && self.entered_calls.contains(&call)
                && self.call_dispatch.get(&call) == Some(&true)
                && arguments.iter().all(|argument| {
                    self.completed_arguments
                        .contains(&self.unit_expression(argument.value))
                })
                && flows.next.as_ref().is_some_and(|next| {
                    next.loans
                        .iter()
                        .all(|loan| loan.owner != super::super::ActiveLoanOwner::Call(call))
                })
            {
                staged.publish(self);
            } else if self.diagnostics.len() == diagnostic_count {
                self.emit_borrow_binding_diagnostic(
                    crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                    "Map receiver continuation did not complete its exact call",
                    self.parsed.ast().expressions().get(id)?.span(),
                )?;
            }
        }
        Ok(flows)
    }
}
