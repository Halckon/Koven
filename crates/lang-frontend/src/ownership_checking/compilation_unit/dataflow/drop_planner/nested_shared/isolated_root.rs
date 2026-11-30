//! One actual isolated Planner traversal, including the selected root's lambdas.
//! No flat fallback and no reconstruction of ownership facts.
use super::*;
use crate::type_checking::UnitItemId;

impl DropPlanner<'_, '_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn route_nested_callable_root(
        &mut self,
        root: crate::ast::ItemId,
    ) -> Result<bool, OwnershipCheckingError> {
        let Some(request) = self.checker.nested_shared.as_ref() else {
            return Ok(false);
        };
        let expected = {
            let watch = request.borrow();
            if watch.physical.is_none()
                || watch.obstruction.is_none()
                || watch.item != UnitItemId::new(self.checker.source_unit, root)
            {
                return Ok(false);
            }
            ([watch.initial, watch.child, watch.wrapper], watch.provider)
        };
        let ([thin, child, wrapper], provider) = expected;
        request.borrow_mut().isolated_root = true;
        let at = self.iteration_actions.finite_cleanup_checkpoint();
        let facts = self.facts.len();
        // Same general isolation boundary as exact conditional Break. No
        // because-it-is-Break exit rules or cloned dynamic state are reused.
        let mut isolated = Self::with_indices(self.checker, self.liveness.share(), Some(self));
        isolated.owner_observation_enabled = false;
        isolated.iteration_actions.enabled = self.iteration_actions.enabled;
        isolated.item(root)?;
        for lambda in [thin, child, wrapper] {
            let node = self
                .checker
                .parsed
                .ast()
                .expressions()
                .get(lambda.expression())?;
            let crate::parser::Expression::Lambda {
                parameters, body, ..
            } = node.payload()
            else {
                request.borrow_mut().reader_pending =
                    Some(Err("isolated nested declaration is not a real lambda"));
                return Ok(true);
            };
            if !parameters.is_empty() || !self.checker.visited_lambdas.contains(&lambda) {
                request.borrow_mut().reader_pending = Some(Err(
                    "isolated nested declaration not checked at its own site",
                ));
                return Ok(true);
            }
            isolated.plan_lambda_body(lambda.expression(), parameters, *body)?;
        }
        if !at.same_record(&self.iteration_actions.finite_cleanup_checkpoint())
            || facts != self.facts.len()
            || isolated.planned_iterations.len() != 1
            || !isolated.planned_iterations.contains(&provider)
            || !isolated.resource_deferred.is_empty()
            || !isolated.loop_boundaries.is_empty()
            || isolated.scope_depth != 0
            || !isolated.iteration_actions.has_only_nested_call_windows()
            || !isolated.iteration_temporary_scopes.is_empty()
            || !isolated.iteration_conditional_scopes.is_empty()
            || !isolated.borrow_binding_transports.is_empty()
            || !isolated.pending_borrow_handoffs.is_empty()
            || !isolated.borrow_source_unwind_actions.is_empty()
            || !isolated.paired_range_terminals.is_empty()
            || !isolated.nested_return_seals.is_empty()
            || !isolated.conditional_receiver_facts.is_empty()
            || !isolated.string_clone_loan_ends.is_empty()
            || !isolated.mixed_break_completed.is_empty()
            || !isolated.mixed_owned_wrappers.is_empty()
            || !isolated.alternative_terminals.is_empty()
        {
            request.borrow_mut().reader_pending = Some(Err(
                "isolated callable root failed disjoint residual checks",
            ));
            return Ok(true);
        }
        // Keep original observation identity in its own analysis. The dense
        // residual never receives these action or flat drop rows.
        let drops = isolated
            .facts
            .iter()
            .map(|row| row.into_unit(self.checker.source_unit))
            .collect::<Vec<_>>();
        let actions = isolated
            .iteration_actions
            .finish(self.checker.source_unit, self.checker.parsed.source_id());
        self.checker.escrow_marker_reader(&drops, &actions, true);
        if let Some(Ok(reader)) = request.borrow_mut().reader_pending.as_mut() {
            reader.isolated_actions = Some(actions);
        }
        Ok(true)
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn isolated_nested_callable_lambda(
        &self,
        lambda: UnitExpressionId,
    ) -> bool {
        self.checker.nested_shared.as_ref().is_some_and(|request| {
            let watch = request.borrow();
            watch.isolated_root && [watch.initial, watch.child, watch.wrapper].contains(&lambda)
        })
    }
}

impl Checker<'_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn audit_marker_dense_residual(
        &mut self,
        plan: &super::super::Analysis,
    ) {
        let Some(request) = &self.nested_shared else {
            return;
        };
        let mut watch = request.borrow_mut();
        if !watch.isolated_root {
            return;
        }
        let provider = watch.provider;
        let item = self.parsed.ast().items().get(watch.item.item()).ok();
        let within = |span: crate::source::Span| {
            item.is_some_and(|node| {
                let actual = node.span();
                span.source_id() == actual.source_id()
                    && actual.start() <= span.start()
                    && span.end() <= actual.end()
            })
        };
        let Some(Ok(reader)) = watch.reader_pending.as_ref() else {
            return;
        };
        let reader_call = reader.call;
        let selected_calls = [watch.terminal, reader_call, watch.indirect_call];
        let reader_argument = reader.loan.argument();
        let is_reader = |loan: &crate::ownership_checking::UnitLoanFact| {
            loan.call() == reader_call || loan.argument() == reader_argument
        };
        use crate::ownership_checking::{UnitIterationCleanupAction as C, UnitLoanAction as A};
        let uses_selected = |action: &C| match action {
            C::EndCallLoan(loan) => is_reader(loan),
            C::EndBinding { statement, .. }
            | C::EndElement(statement)
            | C::FinishProvider(statement)
            | C::EndSource(statement) => *statement == provider,
            _ => false,
        };
        if !reader.owns_isolated_actions()
            || item.is_none()
            || !plan.deferred.is_empty()
            || plan
                .iterations
                .iter()
                .any(|row| row.descriptor().statement() == provider)
            || plan
                .iteration_required_exits
                .iter()
                .any(|(owner, _, _)| *owner == provider)
            || plan
                .iteration_owner_scopes
                .iter()
                .any(|(owner, _, _)| *owner == provider)
            || plan
                .iteration_loan_ends
                .iter()
                .any(|(_, action)| uses_selected(action))
            || plan
                .direct_call_loan_ends
                .iter()
                .any(|end| is_reader(end.loan()))
            || plan.loan_action_observations.iter().any(|catalog| {
                catalog.action(&reader.begin).is_some()
                    || catalog.action(&reader.end).is_some()
                    || catalog
                        .regions()
                        .iter()
                        .any(|region| selected_calls.contains(&region.call()))
            })
            || plan.drops.iter().any(|row| within(row.value_origin()))
            || plan
                .loan_action_observations
                .iter()
                .flat_map(|row| row.actions())
                .any(|action| match action {
                    A::Begin(loan) => within(loan.begin_span()) || is_reader(loan),
                    A::Cleanup { action, .. } => uses_selected(action),
                    _ => false,
                })
        {
            watch.reader_pending = Some(Err(
                "dense residual contains selected root or deferred action",
            ));
            return;
        }
        let Some(physical) = watch.physical.as_mut() else {
            return;
        };
        let matching = self.iterations.get(&provider).is_some_and(|actual| {
            actual.descriptor().statement() == provider
                && physical.template.as_ref() == Some(actual)
        });
        if !matching {
            watch.reader_pending =
                Some(Err("original Checker provider template absent or changed"));
            return;
        }
        // Keep the original Checker template in the same scoped packet that
        // owns its original catalog; ordinary aggregation cannot copy it.
        physical.template = self.iterations.remove(&provider);
    }
}

impl ReaderEscrow {
    pub(super) fn owns_isolated_actions(&self) -> bool {
        let Some([catalog]) = self.isolated_actions.as_deref() else {
            return false;
        };
        let Some(drop) = self.terminal_drop else {
            return false;
        };
        let UnitDropPoint::CallReturn(terminal_call) = drop.point() else {
            return false;
        };
        let [terminal, reader, indirect] = catalog.regions() else {
            return false;
        };
        use crate::ownership_checking::{
            UnitIterationCleanupAction as Cleanup, UnitLoanAction as Action, UnitLoanActionCoverage,
        };
        if [terminal.call(), reader.call(), indirect.call()]
            != [terminal_call, self.call, self.indirect.held.call]
            || terminal_call == self.call
            || terminal_call == self.indirect.held.call
            || self.call == self.indirect.held.call
            || [terminal, reader, indirect].into_iter().any(|region| {
                region.call().source_unit() != catalog.source()
                    || region.callable().is_some()
                    || region.coverage() != UnitLoanActionCoverage::Unsupported
            })
            || ![terminal, reader, indirect]
                .into_iter()
                .all(|region| catalog.owns_region(region))
            || [
                terminal.protocol_version(),
                reader.protocol_version(),
                indirect.protocol_version(),
            ] != [1, 3, 1]
            || terminal.action_ids().len() != 1
            || indirect.action_ids().len() != 0
            || !reader
                .action_ids()
                .eq([self.begin.clone(), self.end.clone()])
        {
            return false;
        }
        let Some(terminal_id) = terminal.action_ids().next() else {
            return false;
        };
        if catalog.action(&terminal_id)
            != Some(&Action::Cleanup {
                point: drop.point(),
                action: Cleanup::Drop(drop),
            })
        {
            return false;
        }
        catalog.source() == self.call.source_unit()
            && super::super::super::conditional_break::reader_end::checked_action_pair(
                catalog, &self.loan,
            ) == Some((self.begin.clone(), self.end.clone()))
            && catalog.action(&self.begin) == Some(&self.rows[0])
            && catalog.action(&self.end) == Some(&self.rows[1])
            && catalog.actions().iter().all(|row| match row {
                Action::Begin(_)
                | Action::Cleanup {
                    action: Cleanup::EndCallLoan(_),
                    ..
                } => self.rows.contains(row),
                Action::Cleanup {
                    action:
                        Cleanup::EndBinding { .. }
                        | Cleanup::EndElement(_)
                        | Cleanup::FinishProvider(_)
                        | Cleanup::EndSource(_)
                        | Cleanup::EndCaptureLoan { .. }
                        | Cleanup::Drop(_),
                    ..
                } => true,
                _ => false,
            })
    }
}

impl Watch {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn can_hold_residual(
        &self,
    ) -> bool {
        self.isolated_root
            && self
                .reader_pending
                .as_ref()
                .is_some_and(|row| row.as_ref().is_ok_and(ReaderEscrow::owns_isolated_actions))
            && self
                .physical
                .as_ref()
                .is_some_and(|row| row.template.is_some())
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn hold_residual_diagnostic(
        &mut self,
        original: crate::diagnostic::Diagnostic,
    ) {
        debug_assert!(self.held_residual_diagnostic.is_none());
        self.held_residual_diagnostic = Some(original);
    }
}

pub(in crate::ownership_checking::compilation_unit) fn take_residual_obstruction(
    request: Option<&Request>,
    raw: &super::super::super::Analysis,
) -> Option<(crate::diagnostic::Diagnostic, bool)> {
    let mut watch = request?.borrow_mut();
    let original = watch.held_residual_diagnostic.take()?;
    let approved = raw.diagnostics.is_empty()
        && raw.deferred.is_empty()
        && watch.reader_pending.as_ref().is_some_and(|row| {
            row.as_ref().is_ok_and(|reader| {
                reader.owns_isolated_actions()
                    && raw.callable_provenance.entered_calls.contains(&reader.call)
            })
        })
        && !raw
            .iterations
            .iter()
            .chain(&raw.iteration_templates)
            .any(|template| template.descriptor().statement() == watch.provider);
    if !approved {
        watch.reader_pending = None;
    }
    Some((original, approved))
}

pub(in crate::ownership_checking::compilation_unit) fn veto_invalid_residual(
    request: Option<&Request>,
) {
    if let Some(request) = request {
        request.borrow_mut().reader_pending = None;
    }
}
