//! Source与element的独立Shared loan覆盖完整body/backedge，绝不消费element。
use super::{
    AccessKind, ActiveLoan, ActiveLoanOwner, ActiveLoanTarget, Checker, ExpressionUse, Flows,
    LoanKind, OwnershipCheckingError, State, merge_state,
};
use crate::{
    ast::{ExpressionId, StatementId},
    diagnostic::{Diagnostic, Severity},
    name_resolution::UnitSymbolId,
    ownership_checking::{
        OwnershipBindingKind, UnitIterationOwnershipPlan, UnitIterationSourceAccess,
        UnitLoanTarget, UnitOwnershipPlace,
    },
    source::Span,
    type_checking::UnitStatementId,
};
use std::collections::BTreeSet;

struct IterationSeed {
    prefix: Flows,
    statement: UnitStatementId,
    symbols: Vec<UnitSymbolId>,
    span: Span,
    errors: usize,
    pending_range: Option<Box<PendingRangeIteration>>,
    named_transfer_guard: Option<super::super::iteration::NamedRangeTransferGuard>,
}

struct PendingRangeIteration {
    staged: StagedRangeIteration,
    guard: super::inline_range_custody::IterationGuard,
    source: ExpressionId,
    loan_start: usize,
    call_use_start: usize,
}

enum IterationPrefix {
    Complete(Flows),
    Recovery { prefix: Flows, errors: usize },
    Ready(IterationSeed),
}

/// Candidate-local Range metadata. Deriving the source and changing local
/// flow custody must not make this pair visible to the planner prematurely.
pub(super) struct StagedRangeIteration {
    pub(super) range: super::range_construction::StagedRangeUse,
    pub(super) plan: UnitIterationOwnershipPlan,
    pub(super) required_guard: Option<crate::type_checking::UnitExpressionId>,
}

impl StagedRangeIteration {
    pub(super) fn publish(
        self,
        checker: &mut Checker<'_>,
        proof: Option<super::neutral_guard::NeutralGuard>,
    ) -> bool {
        let descriptor = self.plan.descriptor();
        let statement = descriptor.statement();
        if !self.required_guard.is_none_or(|guard| {
            guard.source_unit() == statement.source_unit()
                && proof.is_some_and(|proof| proof.proves(guard))
        }) || self.range.expression() != descriptor.source()
            && self.plan.range_source_call != Some(self.range.expression())
            || self.plan.source() != Some(self.range.origin())
            || self.range.site() != crate::ownership_checking::RangeUseSite::Iteration
        {
            return false;
        }
        checker.publish_range_use(self.range);
        checker.iterations.insert(statement, self.plan);
        true
    }
}

impl Checker<'_> {
    pub(super) fn check_iteration(
        &mut self,
        statement: StatementId,
        source: ExpressionId,
        body: StatementId,
        state: State,
        witness: super::escape_witness::IterationWitness,
    ) -> Result<Flows, OwnershipCheckingError> {
        #[cfg(test)]
        super::tests::record_iteration_entry(UnitStatementId::new(self.source_unit, statement));
        let mut seed = match self.prepare_iteration(statement, source, body, state)? {
            IterationPrefix::Complete(prefix) => return Ok(prefix),
            IterationPrefix::Recovery { mut prefix, errors } => {
                let Some(base) = prefix.next.as_mut() else {
                    return Ok(prefix);
                };
                base.origins.attach(&self.callable_sources.arena);
                let headers = base.origins.begin_loop();
                return self
                    .check_maybe_loop(prefix, body, body, errors, &headers, true)
                    .map(|(flows, _)| flows);
            }
            IterationPrefix::Ready(seed) => seed,
        };
        let Some(mut next) = seed.prefix.next.take() else {
            return Ok(seed.prefix);
        };
        let statement = seed.statement;
        next.origins.attach(&self.callable_sources.arena);
        let headers = next.origins.begin_loop();
        if let Some(chosen) = self
            .test_state
            .selected_owned_loop
            .as_deref_mut()
            .filter(|c| c.provider(statement))
        {
            chosen.state(
                super::drop_planner::finite_selected_loop_plan::Stage::Entry,
                &next,
            );
        }
        let fresh = super::fresh_list_body::begin(self, statement, body, &next);
        self.fresh_list_body.enter(fresh);
        let pending = seed.pending_range.take();
        let named_guard = seed.named_transfer_guard.take();
        let (body_flows, proof) = if let Some(pending) = &pending {
            match self.with_exact_guard(pending.guard.control, pending.guard.condition, |checker| {
                checker.check_statement(body, next.clone())
            }) {
                Ok((flows, proof)) => (Ok(flows), proof),
                Err(error) => (Err(error), None),
            }
        } else if let Some(guard) = named_guard {
            match self.with_exact_guard(guard.control, guard.condition, |checker| {
                checker.check_statement(body, next.clone())
            }) {
                Ok((flows, proof)) => (Ok(flows), proof),
                Err(error) => (Err(error), None),
            }
        } else {
            (self.check_statement(body, next.clone()), None)
        };
        super::fresh_list_body::finish(self, fresh, &next, &body_flows);
        let errors = seed.errors;
        let finished = body_flows.and_then(|body_flows| {
            self.finish_iteration(seed, body, next, &headers, body_flows, witness)
        });
        if let Some(guard) = named_guard {
            if finished.is_ok()
                && self.diagnostics.len() == errors
                && proof.is_some_and(|proof| proof.proves(guard.condition))
                && let Some(plan) = self.iterations.get_mut(&statement)
            {
                plan.named_range_transfer_guard = Some(guard);
            }
            return finished;
        }
        if let Some(pending) = pending {
            let PendingRangeIteration {
                staged,
                source,
                loan_start,
                call_use_start,
                ..
            } = *pending;
            if finished.is_err() || self.diagnostics.len() != errors || !staged.publish(self, proof)
            {
                self.loans.truncate(loan_start);
                self.borrow_results.call_uses.truncate(call_use_start);
                if finished.is_ok() && self.diagnostics.len() == errors {
                    self.emit_borrow_binding_diagnostic(
                        crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                        "inline Range guard custody is not proven on both exits",
                        self.parsed.ast().expressions().get(source)?.span(),
                    )?;
                }
            }
        }
        finished
    }

    // Descriptor resolution and registration do not recurse into the iteration
    // body. Keep their debug-build temporaries off the recursive frame.
    #[inline(never)]
    fn prepare_iteration(
        &mut self,
        statement: StatementId,
        source: ExpressionId,
        body: StatementId,
        state: State,
    ) -> Result<IterationPrefix, OwnershipCheckingError> {
        let statement_id = UnitStatementId::new(self.source_unit, statement);
        if self
            .typed
            .diagnostic_iteration_header_rejected(statement_id)
            || self.typed.diagnostic_iteration_source_pending(statement_id)
        {
            let errors = self.diagnostics.len();
            let prefix = self.check_expression(source, state, ExpressionUse::Read)?;
            return Ok(IterationPrefix::Recovery { prefix, errors });
        }
        if !crate::type_checking::map_iteration_validation::validate_unit_map_iteration_facts(
            self.parsed,
            self.names,
            self.typed,
            statement_id,
            self.typed.diagnostic_map_iteration(statement_id),
            self.typed.diagnostic_sequential_iteration(statement_id),
        ) {
            return Err(OwnershipCheckingError::InvalidMapIteration {
                source_unit: Some(self.source_unit.index()),
                statement: statement.index(),
            });
        }
        let map_descriptor = self.typed.diagnostic_map_iteration(statement_id).copied();
        let numeric = self
            .typed
            .diagnostic_sequential_iteration(UnitStatementId::new(self.source_unit, statement))
            .is_some_and(|plan| plan.delivery() == crate::type_checking::ParameterMode::Value);
        let errors = self.diagnostics.len();
        let previous = self.allowed_borrow_call;
        let range = crate::ownership_checking::borrow_result::borrow_result_call(
            self.parsed,
            source,
            |actual| self.range_expression_is_proven(actual),
        );
        if let Some(actual) = range {
            self.allowed_borrow_call = Some(actual);
        }
        let inline = range.and_then(|carrier| {
            self.inline_range_iteration_scope(statement, source, carrier, body)
        });
        let guarded = inline.as_ref().and_then(|(_, guard)| *guard);
        let previous_inline = inline.map(|(scope, _)| self.inline_range.replace(scope));
        let loan_start = self.loans.len();
        let call_use_start = self.borrow_results.call_uses.len();
        let checked = if map_descriptor.is_some() {
            self.check_map_iteration_source(source, state)
        } else {
            self.check_expression(
                source,
                state,
                if numeric {
                    ExpressionUse::Read
                } else {
                    ExpressionUse::Place {
                        parameter_span: None,
                    }
                },
            )
        };
        self.allowed_borrow_call = previous;
        let mut checked = checked;
        let mut staged_range = None;
        if let Ok(prefix) = &mut checked
            && let Some(actual) = range
            && prefix.next.is_some()
            && self.diagnostics.len() == errors
            && let Some((fact, handoff)) = self.stage_range_use(
                actual,
                crate::ownership_checking::RangeUseSite::Iteration,
                loan_start,
            )
        {
            handoff.continue_to(ActiveLoanOwner::IterationSource(statement_id), prefix);
            staged_range = Some(fact);
        }
        if let Some(previous) = previous_inline {
            self.inline_range = previous;
        }
        let mut prefix = checked?;
        let Some(base) = prefix.next.as_mut() else {
            return Ok(IterationPrefix::Complete(prefix));
        };
        if map_descriptor.is_some() && self.diagnostics.len() != errors {
            return Ok(IterationPrefix::Recovery { prefix, errors });
        }
        let statement = UnitStatementId::new(self.source_unit, statement);
        let descriptor = self
            .typed
            .diagnostic_sequential_iteration(statement)
            .cloned();
        if descriptor.is_none() && map_descriptor.is_none() {
            return Err(OwnershipCheckingError::InvalidUnitArgumentType {
                source_unit: self.source_unit.index(),
                expression: source.index(),
            });
        }
        let span = self.parsed.ast().expressions().get(source)?.span();
        let map_source_access = if map_descriptor.is_some() {
            self.place(source)?
                .filter(|place| base.non_owning.contains_key(&place.root()))
                .map(|_| UnitIterationSourceAccess::Shared)
        } else {
            None
        };
        let actual_source = range.unwrap_or(source);
        // 元素之内再经下标到达的来源（`hs[0].xs[1]`）与临时容器元素的字段没有可登记的借用位置。
        if !numeric
            && range.is_none()
            && self.borrowed_operand_place(source)?.is_none()
            && self.projects_into_element(source)?
        {
            if self.diagnostics.len() == errors {
                self.emit_borrow_binding_diagnostic(
                    crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                    "iterating a container reached through a nested or temporary container element is not yet supported",
                    span,
                )?;
            }
            return Ok(IterationPrefix::Recovery { prefix, errors });
        }
        let range_fact = staged_range
            .as_ref()
            .or_else(|| self.range_use(actual_source));
        let rc_place = if !numeric && range_fact.is_none() {
            match self.rc_value_receiver(source)? {
                Some(receiver) => self.place(receiver)?,
                None => None,
            }
        } else {
            None
        };
        let target = if numeric {
            None
        } else {
            Some(if let Some(fact) = range_fact {
                fact.origin().clone()
            } else if let Some(place) = self.borrowed_operand_place(source)?.or(rc_place) {
                // 元素的字段作来源时（`ps[0].xs`）借用整个元素，并登记该字段的就地读取。
                self.prove_element_field(source)?;
                let place = if map_descriptor.is_some() {
                    self.canonical_borrow_place(&place, base)
                } else {
                    place
                };
                // Source evaluation already diagnosed invalid access; there is no
                // provider loan to acquire from that rejected value.
                if self.diagnostics.len() == errors
                    && self.access_place(&place, AccessKind::SharedLoan, span, None, base)?
                {
                    base.loans.push(ActiveLoan {
                        owner: ActiveLoanOwner::IterationSource(statement),
                        target: ActiveLoanTarget::Place(place.clone()),
                        kind: LoanKind::Shared,
                        reserved: false,
                        origin: span,
                    });
                }
                UnitLoanTarget::Place(place)
            } else {
                let owner = if map_descriptor.is_some() {
                    self.map_iteration_temporary_owner(source)?
                } else {
                    self.temporary_projection_owner(source)?
                        .or(self.temporary_expression_origin(source)?)
                }
                .ok_or(OwnershipCheckingError::InvalidUnitArgumentPlace {
                    source_unit: self.source_unit.index(),
                    expression: source.index(),
                })?;
                UnitLoanTarget::Temporary(owner)
            })
        };
        let source_access = map_source_access.unwrap_or(match target.as_ref() {
            None => UnitIterationSourceAccess::Owned,
            Some(UnitLoanTarget::Place(place)) if base.non_owning.contains_key(&place.root()) => {
                UnitIterationSourceAccess::Shared
            }
            Some(UnitLoanTarget::Place(place))
                if self.symbol_kind(place.root())
                    == Some(crate::name_resolution::SymbolKind::Field) =>
            {
                match self.current_receiver.map(|receiver| receiver.mode) {
                    Some(crate::type_checking::ParameterMode::Inout) => {
                        UnitIterationSourceAccess::Exclusive
                    }
                    Some(crate::type_checking::ParameterMode::Value) => {
                        UnitIterationSourceAccess::Owned
                    }
                    _ => UnitIterationSourceAccess::Shared,
                }
            }
            Some(UnitLoanTarget::Place(place)) => self.bindings.get(&place.root()).map_or(
                UnitIterationSourceAccess::Owned,
                |binding| match binding.kind() {
                    OwnershipBindingKind::Owned => UnitIterationSourceAccess::Owned,
                    OwnershipBindingKind::Shared => UnitIterationSourceAccess::Shared,
                    OwnershipBindingKind::Exclusive => UnitIterationSourceAccess::Exclusive,
                },
            ),
            Some(UnitLoanTarget::This(_)) => UnitIterationSourceAccess::Shared,
            Some(UnitLoanTarget::Temporary(_)) => UnitIterationSourceAccess::Temporary,
        });
        let symbols = if let Some(plan) = map_descriptor {
            plan.bindings().to_vec()
        } else {
            descriptor
                .as_ref()
                .map(|plan| plan.binding().symbols().collect())
                .unwrap_or_default()
        };
        let bindings = symbols
            .iter()
            .map(|symbol| {
                self.bindings.get(symbol).copied().ok_or(
                    OwnershipCheckingError::InvalidUnitSymbol {
                        source_unit: symbol.source_unit().index(),
                        symbol: symbol.symbol().index(),
                    },
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        for (index, binding) in bindings.iter().enumerate() {
            let symbol = binding.symbol();
            base.moved.remove(&symbol);
            if !numeric {
                let owner = if map_descriptor.is_some() {
                    ActiveLoanOwner::MapIterationBinding {
                        statement,
                        source: self.unit_expression(source),
                        component: if index == 0 {
                            crate::ownership_checking::MapIterationComponent::Key
                        } else {
                            crate::ownership_checking::MapIterationComponent::Value
                        },
                    }
                } else {
                    ActiveLoanOwner::IterationElement(statement)
                };
                Self::register_shared_iteration_binding(
                    base,
                    symbol,
                    binding.declaration_span(),
                    owner,
                );
            }
        }
        let mut pending_range = None;
        let mut named_transfer_guard = None;
        if let Some(descriptor) = map_descriptor {
            let origin = target.ok_or(OwnershipCheckingError::InvalidMapIteration {
                source_unit: Some(self.source_unit.index()),
                statement: statement.statement().index(),
            })?;
            let bindings: [crate::ownership_checking::UnitOwnershipBindingDescriptor; 2] = bindings
                .try_into()
                .map_err(|_| OwnershipCheckingError::InvalidMapIteration {
                    source_unit: Some(self.source_unit.index()),
                    statement: statement.statement().index(),
                })?;
            let loans = [
                crate::ownership_checking::MapIterationComponent::Key,
                crate::ownership_checking::MapIterationComponent::Value,
            ]
            .map(|component| crate::ownership_checking::MapIterationLoan {
                statement,
                source: descriptor.source(),
                component,
                binding: match component {
                    crate::ownership_checking::MapIterationComponent::Key => {
                        descriptor.key_binding()
                    }
                    crate::ownership_checking::MapIterationComponent::Value => {
                        descriptor.value_binding()
                    }
                },
                origin: origin.clone(),
            });
            if self.diagnostics.len() == errors {
                self.map_iterations.insert(
                    statement,
                    crate::ownership_checking::UnitMapIterationOwnershipPlan {
                        descriptor,
                        source: crate::ownership_checking::IterationSource::BorrowedSource(origin),
                        source_access,
                        bindings,
                        loans,
                        exits: Vec::new(),
                    },
                );
            }
        } else if let Some(descriptor) = descriptor {
            let plan = UnitIterationOwnershipPlan {
                descriptor,
                fresh_local_borrow: None,
                named_range_transfer_guard: None,
                range_source_call: range
                    .filter(|actual| staged_range.is_some() || self.range_use(*actual).is_some())
                    .map(|actual| self.unit_expression(actual)),
                source: target.map_or_else(
                    || {
                        crate::ownership_checking::IterationSource::OwnedSnapshot(
                            self.unit_expression(source),
                        )
                    },
                    crate::ownership_checking::IterationSource::BorrowedSource,
                ),
                source_access,
                bindings,
                exits: Vec::new(),
            };
            if let Some(range) = staged_range {
                let staged_source = range
                    .upstream_source_loan()
                    .map_or(source, |upstream| upstream.call().expression());
                let staged = StagedRangeIteration {
                    range,
                    plan,
                    required_guard: guarded.map(|guard| guard.condition),
                };
                if let Some(guard) = guarded {
                    pending_range = Some(Box::new(PendingRangeIteration {
                        staged,
                        guard,
                        source: staged_source,
                        loan_start,
                        call_use_start,
                    }));
                } else if !staged.publish(self, None) {
                    return Err(OwnershipCheckingError::InvalidUnitArgumentType {
                        source_unit: self.source_unit.index(),
                        expression: source.index(),
                    });
                }
            } else if guarded.is_none() {
                named_transfer_guard =
                    self.named_transfer_guard_candidate(source, body, base, &plan);
                self.iterations.insert(statement, plan);
            }
        }
        Ok(IterationPrefix::Ready(IterationSeed {
            prefix,
            statement,
            symbols,
            span,
            errors,
            pending_range,
            named_transfer_guard,
        }))
    }

    fn named_transfer_guard_candidate(
        &self,
        source: ExpressionId,
        body: StatementId,
        state: &State,
        plan: &UnitIterationOwnershipPlan,
    ) -> Option<super::super::iteration::NamedRangeTransferGuard> {
        use crate::{
            ownership_checking::{BorrowBindingStorage, NamedRangeLoopTransfer},
            parser::{Expression, Statement},
            type_checking::IterationProvider,
        };
        if plan.descriptor().provider() != IterationProvider::RangeView
            || plan.source_access() != UnitIterationSourceAccess::Shared
        {
            return None;
        }
        let ast = self.parsed.ast();
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let [read_stmt, guard_stmt] = elements.as_slice() else {
            return None;
        };
        let expression = |stmt| match ast.statements().get(stmt).ok()?.payload() {
            Statement::Expression { expression } => Some(*expression),
            _ => None,
        };
        let control = expression(*guard_stmt)?;
        let Expression::If {
            condition,
            then_branch,
            else_branch: None,
            ..
        } = ast.expressions().get(control).ok()?.payload()
        else {
            return None;
        };
        let guard = self.exact_true_comparison_guard(*condition)?;
        let Statement::ControlBody { elements } =
            ast.statements().get(*then_branch).ok()?.payload()
        else {
            return None;
        };
        let [terminal] = elements.as_slice() else {
            return None;
        };
        let (jump, lexical_block) = match ast.statements().get(*terminal).ok()?.payload() {
            // The additional scope has no declarations or preceding effects.
            Statement::Block { elements } => {
                let [only] = elements.as_slice() else {
                    return None;
                };
                (expression(*only)?, true)
            }
            _ => (expression(*terminal)?, false),
        };
        let transfer = match ast.expressions().get(jump).ok()?.payload() {
            Expression::Continue { .. } if !lexical_block => {
                NamedRangeLoopTransfer::Continue(self.unit_expression(jump))
            }
            Expression::Break { .. } if !lexical_block => {
                NamedRangeLoopTransfer::Break(self.unit_expression(jump))
            }
            Expression::Return { value: None, .. } => {
                NamedRangeLoopTransfer::Return(self.unit_expression(jump))
            }
            _ => return None,
        };
        let [element] = plan.bindings() else {
            return None;
        };
        let Expression::Call { arguments, .. } = ast
            .expressions()
            .get(expression(*read_stmt)?)
            .ok()?
            .payload()
        else {
            return None;
        };
        let [read] = arguments.as_slice() else {
            return None;
        };
        let subject = self.place(read.value).ok()??;
        if !subject.is_root() || subject.root() != element.symbol() {
            return None;
        }
        let child = self.place(source).ok()??;
        if !child.is_root()
            || !matches!(plan.source(), Some(UnitLoanTarget::Place(place)) if *place == child)
        {
            return None;
        }
        let origin = state.borrow_bindings.get(&child.root())?;
        let fact = self
            .borrow_results
            .bindings
            .iter()
            .rev()
            .find(|row| row.binding() == child.root())?;
        let edge = fact.source_loan()?;
        if fact.storage() != BorrowBindingStorage::NewRangeDescriptor
            || edge.call() != fact.initializer()
            || edge.argument().source_unit() != self.source_unit
        {
            return None;
        }
        let parent = self.place(edge.argument().expression()).ok()??;
        if !parent.is_root()
            || parent == child
            || state.borrow_bindings.get(&parent.root()) != Some(origin)
        {
            return None;
        }
        Some(super::super::iteration::NamedRangeTransferGuard {
            control: self.unit_expression(control),
            condition: guard.guard,
            transfer,
        })
    }

    // Commit/exhaustion bookkeeping is only live after recursion returns.
    #[inline(never)]
    fn finish_iteration(
        &mut self,
        seed: IterationSeed,
        body: StatementId,
        mut next: State,
        headers: &[(
            UnitSymbolId,
            crate::ownership_checking::callable_provenance::graph::NodeId,
        )],
        mut body_flows: Flows,
        witness: super::escape_witness::IterationWitness,
    ) -> Result<Flows, OwnershipCheckingError> {
        let IterationSeed {
            mut prefix,
            statement,
            symbols,
            span,
            errors,
            pending_range: _,
            named_transfer_guard: _,
        } = seed;
        if let Some(chosen) = self
            .test_state
            .selected_owned_loop
            .as_deref_mut()
            .filter(|c| c.provider(statement))
        {
            chosen.flow(
                super::drop_planner::finite_selected_loop_plan::Stage::Completed,
                &body_flows,
            );
        }
        self.observe_idle_owned_provider(statement.statement(), &body_flows);
        if self.diagnostics.len() == errors {
            self.check_loop_backedge(body, body, &body_flows)?;
            if let Some(retention) = &mut self.test_state.rotation
                && let Some(plan) = self.iterations.get(&statement)
            {
                retention.observe_provider(plan, &next, &body_flows);
            }
            self.check_loop_capture_transport(statement.statement(), body, &next, &body_flows)?;
            if self.diagnostics.len() == errors {
                self.check_loop_carried_captures(
                    statement.statement(),
                    body,
                    &next,
                    &mut body_flows,
                )?;
            }
            for state in [body_flows.next.as_ref(), body_flows.continues.as_deref()]
                .into_iter()
                .flatten()
            {
                self.reject_surviving_iteration_capture(
                    state,
                    &self.statement_live_after[body.index()].clone(),
                    &symbols,
                    span,
                )?;
            }
            if let Some(state) = &body_flows.breaks {
                self.reject_surviving_iteration_capture(
                    state,
                    &self.statement_live_after[statement.statement().index()].clone(),
                    &symbols,
                    span,
                )?;
            }
        }
        let origins = next.origins.loop_exit(
            headers,
            body_flows.next.as_ref().map(|state| &state.origins),
            body_flows.continues.as_ref().map(|state| &state.origins),
            body_flows.breaks.as_ref().map(|state| &state.origins),
        );
        let body_edges = [
            body_flows.next,
            body_flows.breaks.map(|state| *state),
            body_flows.continues.map(|state| *state),
        ];
        use super::escape_witness::IterationWitness;
        let from_body = || body_edges.iter().flatten().map(State::mutable_for_exit);
        let selected_witnesses = match witness {
            // Only select diagnostic facts; all ordinary flow still merges.
            IterationWitness::Count(Some(0)) => Some(next.mutable_for_exit()),
            IterationWitness::Count(Some(1)) => Some(
                from_body()
                    .reduce(|mut a, b| {
                        a.merge(b);
                        a
                    })
                    .unwrap_or_default(),
            ),
            IterationWitness::Conditional(skipped) => {
                Some(from_body().fold(*skipped, |mut a, b| {
                    a.merge(b);
                    a
                }))
            }
            _ => None,
        };
        for state in body_edges.into_iter().flatten() {
            merge_state(&mut next, state);
        }
        if let Some(witnesses) = selected_witnesses {
            next.select_mutable_for_exit(witnesses);
        }
        next.origins = origins;
        next.loans.retain(|loan| {
            loan.owner != ActiveLoanOwner::IterationSource(statement)
                && loan.owner != ActiveLoanOwner::IterationElement(statement)
                && !matches!(loan.owner, ActiveLoanOwner::MapIterationBinding { statement: owner, .. } if owner == statement)
        });
        for symbol in symbols {
            next.non_owning.remove(&symbol);
            next.moved.remove(&symbol);
        }
        prefix.next = Some(next);
        Ok(prefix)
    }

    /// Register an already resolved non-consuming provider binding in this state.
    /// Its source-qualified owner describes the static role, not a new runtime occurrence.
    fn register_shared_iteration_binding(
        state: &mut State,
        symbol: UnitSymbolId,
        origin: Span,
        owner: ActiveLoanOwner,
    ) {
        state.non_owning.insert(symbol, origin);
        state.loans.push(ActiveLoan {
            owner,
            target: ActiveLoanTarget::Place(UnitOwnershipPlace::new(symbol, Vec::new())),
            kind: LoanKind::Shared,
            reserved: false,
            origin,
        });
    }

    fn reject_surviving_iteration_capture(
        &mut self,
        state: &State,
        live: &BTreeSet<UnitSymbolId>,
        bindings: &[UnitSymbolId],
        boundary: Span,
    ) -> Result<(), OwnershipCheckingError> {
        let closures = state.closure_tree(
            live.iter()
                .filter_map(|symbol| state.closures.get(symbol))
                .flatten()
                .copied(),
        );
        if let Some(loan) = state.loans.iter().find(|loan| {
            matches!(&loan.owner, ActiveLoanOwner::Closure(closure) if closures.contains(closure))
                && matches!(&loan.target, ActiveLoanTarget::Place(place) if bindings.contains(&place.root()))
        }) {
            let mut diagnostic = Diagnostic::new(self.sources, Severity::Error,
                self.codes.borrowed_closure_escape, "borrowed closure cannot outlive its iteration element", boundary)?;
            diagnostic.add_label(self.sources, loan.origin, "iteration element captured here")?;
            self.diagnostics.push(diagnostic);
        }
        Ok(())
    }
}
