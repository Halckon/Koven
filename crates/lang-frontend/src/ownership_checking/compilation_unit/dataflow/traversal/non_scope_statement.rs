//! Keep the non-provider statement dispatcher off the recursive provider stack.
use super::*;
use crate::parser::VariableKind;

impl Checker<'_> {
    #[inline(never)]
    pub(super) fn check_non_scope_statement(
        &mut self,
        id: StatementId,
        statement: Statement,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let loop_exit = matches!(statement, Statement::While { .. } | Statement::Loop { .. });
        let checked: Result<Flows, OwnershipCheckingError> = match statement {
            Statement::Error => Ok(Flows::next(state)),
            Statement::Block { .. }
            | Statement::LambdaBody { .. }
            | Statement::ControlBody { .. }
            | Statement::For { .. } => {
                unreachable!("scope and provider dispatched in check_statement")
            }
            Statement::LocalVariable { declaration } => {
                if let Item::Variable {
                    kind: VariableKind::BorrowVal(marker),
                    name,
                    initializer,
                    ..
                } = self.parsed.ast().items().get(declaration)?.payload()
                {
                    return self.check_borrow_binding(*name, *initializer, *marker, state);
                }
                let diagnostic_count = self.diagnostics.len();
                let mut flows = self.check_item(declaration, state)?;
                if flows.next.is_some()
                    && self.diagnostics.len() == diagnostic_count
                    && let Item::Variable {
                        kind: VariableKind::Val | VariableKind::Var,
                        name,
                        ..
                    } = self.parsed.ast().items().get(declaration)?.payload()
                    && let Some(symbol) = self.marker_symbol(*name).copied()
                {
                    self.formed_owned_locals.push(symbol);
                }
                if let Item::Variable { name, .. } = self
                    .parsed
                    .ast()
                    .items()
                    .get(declaration)?
                    .payload()
                    .clone()
                    && let Some(symbol) = self.marker_symbol(name).copied()
                    && !self.statement_live_after[id.index()].contains(&symbol)
                {
                    for state in [&mut flows.next, &mut flows.breaks, &mut flows.continues]
                        .into_iter()
                        .flatten()
                    {
                        self.release_closure(symbol, state);
                    }
                }
                Ok(flows)
            }
            Statement::LocalDestructuring { initializer, .. } => self.check_expression(
                initializer,
                state,
                ExpressionUse::Consume {
                    parameter_span: None,
                },
            ),
            Statement::While {
                condition, body, ..
            } => {
                let errors = self.diagnostics.len();
                let mut state = state;
                state.origins.attach(&self.callable_sources.arena);
                #[cfg(any(test, feature = "loan-observation-test-support"))]
                let _zero = self.research_zero_header(id, body, &state);
                let headers = state.origins.begin_loop();
                let prefix = self.check_expression(condition, state, ExpressionUse::Read)?;
                let (can_enter, can_skip) = self.ordinary_condition_outcomes(condition);
                if can_enter {
                    let flows =
                        self.check_maybe_loop(prefix, body, id, errors, &headers, can_skip)?;
                    if !can_skip && flows.next.is_none() {
                        self.non_fallthrough_whiles.insert(id.index());
                    }
                    Ok(flows)
                } else {
                    Ok(prefix)
                }
            }
            Statement::Loop { body, .. } => {
                let errors = self.diagnostics.len();
                let body_id = body;
                let mut state = state;
                state.origins.attach(&self.callable_sources.arena);
                let headers = state.origins.begin_loop();
                let entry = state.clone();
                let body = self.check_statement(body, state)?;
                for state in [&body.next, &body.continues].into_iter().flatten() {
                    state.origins.backedge(&headers);
                }
                if self.diagnostics.len() == errors {
                    self.check_loop_backedge(body_id, body_id, &body)?;
                    self.check_loop_capture_transport(id, body_id, &entry, &body)?;
                }
                // Preserve the analyzed successor, not the presence of a syntactic break.
                self.loop_has_exit.insert(id.index(), body.breaks.is_some());
                Ok(Flows {
                    next: body.breaks,
                    ..Flows::default()
                })
            }
            Statement::Expression { expression } => {
                let mut flows = self.check_expression(expression, state, ExpressionUse::Read)?;
                self.release_last_closure_use(expression, &mut flows)?;
                Ok(flows)
            }
        };
        self.finish_checked_statement(id, loop_exit, checked?)
    }
}
