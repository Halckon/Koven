//! Statement dispatch remains mechanical; ownership cleanup stays in the caller.
use super::*;
impl Builder<'_, '_> {
    pub(super) fn statement_inner(
        &mut self,
        statement: StatementId,
    ) -> Result<Lowered, LoweringError> {
        let node = self
            .inputs
            .parsed
            .ast()
            .statements()
            .get(statement)
            .map_err(|_| error(LoweringErrorKind::MissingFact, self.inputs.span))?;
        let span = node.span();
        match node.payload().clone() {
            Statement::Block { elements }
            | Statement::ControlBody { elements }
            | Statement::LambdaBody { elements } => {
                let scope = UnitStatementId::new(self.inputs.source_unit, statement);
                if let Some(pair) = self.inputs.mixed_owned_wrapper
                    && pair.proof.statements().0 == scope
                {
                    return self.lower_mixed_owned_wrapper(pair, scope, &elements, span);
                }
                if let Some(plan) = self.inputs.alternative_owned
                    && plan.caller.root == statement
                {
                    return self.lower_alternative_owned_caller(plan, span);
                }
                if let Some(receipt) = self
                    .inputs
                    .previous_choices
                    .and_then(|plans| plans.get(&scope))
                    .cloned()
                {
                    return self.lower_previous_choice(scope, &elements, &receipt, span);
                }
                if let Some(proof) = self.inputs.owned.comma_when_cleanup(scope) {
                    return self.lower_comma_when(scope, &elements, proof, span);
                }
                if let Some(receipt) = self.inputs.owned.previous_pick_cleanup(scope).cloned() {
                    return self.lower_previous_pick(scope, &elements, &receipt, span);
                }
                if self.inputs.owned.retained_map_choice(scope).is_some() {
                    return self.lower_retained_map_scope(scope, &elements, span);
                }
                if let Some(receipt) = self.inputs.owned.retained_alias_cleanup(scope).cloned() {
                    return self.lower_retained_alias(scope, &elements, &receipt, span);
                }
                if let Some(receipt) = self.inputs.owned.conditional_alias_cleanup(scope).cloned() {
                    return self.lower_conditional_alias(scope, &elements, &receipt, span);
                }
                if let Some(receipt) = self.inputs.owned.nested_callable_cleanup(scope).cloned() {
                    return self.lower_nested_callable(scope, &elements, &receipt, span);
                }
                if let Some(receipt) = self
                    .inputs
                    .owned
                    .owned_conditional_alias_cleanup(scope)
                    .cloned()
                {
                    return self.lower_owned_alias(scope, &elements, &receipt, span);
                }
                if let Some(receipt) = self.inputs.owned.replacement_choice_cleanup(scope).cloned()
                {
                    return self.lower_replacement_choice(scope, &elements, &receipt, span);
                }
                if super::super::common_backing_preflight::outer_scope(self.inputs) == Some(scope)
                    && self.inputs.owned.common_backing_cleanup(scope).is_some()
                {
                    let plan = super::super::common_backing_preflight::inspect(self.inputs)
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                    return self.lower_common_backing(scope, &elements, plan, span);
                }
                let outer_borrows = self.lexical_borrows();
                let mut last = Lowered::Unit;
                let mut elements = elements.into_iter();
                while let Some(element) = elements.next() {
                    if self.nested_borrowed_rebind.take_terminal(
                        scope,
                        UnitStatementId::new(self.inputs.source_unit, element),
                    ) {
                        continue;
                    }
                    last = self.statement(element)?;
                    if last == Lowered::Diverged {
                        self.forget_lexical_borrows(&outer_borrows);
                        for skipped in elements {
                            let span = self.statement_span(skipped)?;
                            self.unreachable_drop_scopes.push(span);
                        }
                        return Ok(Lowered::Diverged);
                    }
                }
                Ok(last)
            }
            Statement::Expression { expression } => {
                #[cfg(test)]
                if self.test_vpl_call == Some(self.unit(expression)) {
                    self.test_vpl_call.take();
                    let result = self
                        .lower_vpl01(expression)?
                        .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
                    return self.finish_expression(expression, result);
                }
                self.expression(expression)
            }
            Statement::LocalVariable { declaration } => self.local_variable(declaration, span),
            Statement::While {
                condition, body, ..
            } => self.while_loop(statement, condition, body, span),
            Statement::Loop { body, .. } => self.loop_statement(statement, body, span),
            Statement::For { source, body, .. } => {
                self.for_statement(statement, source, body, span)
            }
            Statement::LocalDestructuring { initializer, .. } => {
                self.local_destructuring(statement, initializer, span)
            }
            _ => Err(error(LoweringErrorKind::UnsupportedNode, span)),
        }
    }
}
