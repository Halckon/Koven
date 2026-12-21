//! Bounded return-only proof for a nominal constructor's second operand.
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::{ScopeKind, SourceUnitId},
    parser::{CallArgument, Expression, LiteralKind, Statement},
    source::Span,
    type_checking::{BuiltinType, UnitExpressionId, UnitStatementId, UnitTypeId},
};

use super::{super::control_flow::ConstructorWhileExit, BodyChecker};

impl BodyChecker<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn note_checked_constructor_while(
        &mut self,
        source: SourceUnitId,
        statement: StatementId,
        condition: ExpressionId,
        body: StatementId,
        return_type: UnitTypeId,
        diagnostic_count: usize,
        body_has_no_loop_successor: bool,
    ) {
        let statement_id = UnitStatementId::new(source, statement);
        self.parts.checked_bare_return_whiles.remove(&statement_id);
        if !body_has_no_loop_successor
            || !self.body_path_reachable
            || self.diagnostics.len() != diagnostic_count
            || self.callable_loop_bases.is_empty()
            || !self.is_builtin(return_type, BuiltinType::Unit)
        {
            return;
        }
        // Proof is emitted only from a checked real loop frame. The exact body
        // contains no second path, nested callable, break, continue or backedge.
        let ast = self.file(source).ast();
        let Ok(condition_node) = ast.expressions().get(condition) else {
            return;
        };
        let condition_id = UnitExpressionId::new(source, condition);
        if !matches!(
            condition_node.payload(),
            Expression::Literal(LiteralKind::Boolean(true))
        ) || !self
            .parts
            .expression_types
            .get(&condition_id)
            .is_some_and(|&ty| self.is_builtin(ty, BuiltinType::Boolean))
            || self.parts.expression_falls_through.get(&condition_id) != Some(&true)
        {
            return;
        }
        let Ok(body_node) = ast.statements().get(body) else {
            return;
        };
        let Statement::Block { elements } = body_node.payload() else {
            return;
        };
        let [only] = elements.as_slice() else { return };
        let Ok(only) = ast.statements().get(*only) else {
            return;
        };
        let Statement::Expression { expression } = *only.payload() else {
            return;
        };
        let Ok(ret) = ast.expressions().get(expression) else {
            return;
        };
        let return_id = UnitExpressionId::new(source, expression);
        if !matches!(ret.payload(), Expression::Return { value: None, .. })
            || self.parts.expression_falls_through.get(&return_id) != Some(&false)
        {
            return;
        }
        let Ok(loop_node) = ast.statements().get(statement) else {
            return;
        };
        let Some(callable) = self.constructor_while_callable(source, loop_node.span()) else {
            return;
        };
        self.parts.checked_bare_return_whiles.insert(
            statement_id,
            ConstructorWhileExit {
                condition: condition_id,
                body: UnitStatementId::new(source, body),
                callable,
            },
        );
    }

    fn constructor_while_callable(&self, source: SourceUnitId, span: Span) -> Option<Span> {
        let index = self
            .indexes
            .constructor_while_callables
            .get(source.index())?;
        let scopes = self
            .names
            .source_units()
            .get(source.index())?
            .resolution()
            .scopes();
        index
            .get_or_init(|| {
                let mut callables = Vec::with_capacity(scopes.len());
                let mut loops = std::collections::BTreeMap::new();
                for scope in scopes {
                    let callable = match scope.kind() {
                        ScopeKind::Function => scope.span(),
                        ScopeKind::Lambda => None,
                        _ => scope
                            .parent()
                            .and_then(|parent| callables.get(parent.index()))
                            .copied()
                            .flatten(),
                    };
                    callables.push(callable);
                    if scope.kind() == ScopeKind::Loop
                        && let Some(key) = scope.span()
                    {
                        loops
                            .entry((key.start(), key.end()))
                            .and_modify(|owner| *owner = None)
                            .or_insert(callable);
                    }
                }
                loops
            })
            .get(&(span.start(), span.end()))
            .copied()
            .flatten()
    }

    pub(super) fn select_constructor_return_operand(
        &mut self,
        source: SourceUnitId,
        construction: ExpressionId,
        arguments: &[CallArgument],
    ) {
        let [first, second] = arguments else { return };
        let first = UnitExpressionId::new(source, first.value);
        let terminal = UnitExpressionId::new(source, second.value);
        if self.parts.expression_falls_through.get(&first) != Some(&true) {
            return;
        }
        let ast = self.file(source).ast();
        let Ok(second) = ast.expressions().get(second.value) else {
            return;
        };
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = *second.payload()
        else {
            return;
        };
        // Keep ordinary if evaluation intact; the condition itself must have a
        // normal evaluation, and neither arm may be admitted by constant folding.
        if self
            .parts
            .expression_falls_through
            .get(&UnitExpressionId::new(source, condition))
            != Some(&true)
            || self
                .parts
                .structural_boolean_outcomes_at(source, self.file(source), condition)
                != (true, true)
        {
            return;
        }
        let branch = |id| {
            let node = ast.statements().get(id).ok()?;
            let Statement::ControlBody { elements } = node.payload() else {
                return None;
            };
            let [first, tail] = elements.as_slice() else {
                return None;
            };
            let Statement::Expression { expression } = *ast.statements().get(*tail).ok()?.payload()
            else {
                return None;
            };
            if !matches!(
                ast.expressions().get(expression).ok()?.payload(),
                Expression::Literal(LiteralKind::Integer(_))
            ) {
                return None;
            }
            let first = UnitStatementId::new(source, *first);
            Some((first, *self.parts.checked_bare_return_whiles.get(&first)?))
        };
        let (Some(then_proof), Some(else_proof)) = (branch(then_branch), branch(other)) else {
            return;
        };
        if then_proof.0 == else_proof.0 || then_proof.1.callable != else_proof.1.callable {
            return;
        }
        self.parts
            .constructor_return_whiles
            .extend([then_proof, else_proof]);
        self.parts
            .constructor_return_operands
            .insert(UnitExpressionId::new(source, construction), terminal);
    }
}
