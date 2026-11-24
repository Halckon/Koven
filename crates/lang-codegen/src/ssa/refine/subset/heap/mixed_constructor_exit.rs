//! Route the checked scalar construction whose final operand has one early return edge.
use super::*;
use lang_frontend::{
    ast::StatementId,
    parser::{LiteralKind, Statement},
    type_checking::{
        BuiltinType, CallableResultSource, UnitCallTarget, UnitExpressionId, UnitStatementId,
    },
};

impl Checker<'_, '_> {
    /// This only selects the route; the normal constructor check proves deliveries
    /// and the ordinary control-flow builder emits both actual edges.
    pub(super) fn mixed_constructor_exit(
        &self,
        construction: UnitExpressionId,
        prefix: UnitExpressionId,
        last: UnitExpressionId,
    ) -> bool {
        let inputs = self.inputs;
        let typed = inputs.typed;
        let ast = inputs.parsed.ast();
        let test = || {
            let int = |ty| self.kind(ty) == Some(&UnitTypeKind::Builtin(BuiltinType::Int));
            if inputs.receiver.is_some()
                || !self.unit(inputs.return_type)
                || [construction, prefix, last].into_iter().any(|expr| {
                    expr.source_unit() != inputs.source_unit
                        || typed.expression_falls_through(expr) != Some(true)
                })
            {
                return None;
            }
            let call = typed.call(prefix)?;
            if !matches!(call.target(), UnitCallTarget::Declaration(_))
                || !call.arguments().is_empty()
                || !call.instance().type_arguments().is_empty()
                || call.receiver().is_some()
                || call.aborts()
                || call.result_source() != CallableResultSource::Owned
                || !int(self.c(call.return_type()))
            {
                return None;
            }
            let Expression::If {
                condition,
                then_branch,
                else_branch: Some(other),
                ..
            } = ast.expressions().get(last.expression()).ok()?.payload()
            else {
                return None;
            };
            let condition_id = self.id(*condition);
            if !matches!(
                ast.expressions().get(*condition).ok()?.payload(),
                Expression::Name
            ) || !self.expression_type(*condition).is_some_and(|ty| {
                self.kind(ty) == Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
            }) || typed.structural_boolean_outcomes(condition_id) != (true, true)
            {
                return None;
            }
            (self.mixed_constructor_arm(*then_branch, false)
                && self.mixed_constructor_arm(*other, true))
            .then_some(())
        };
        test().is_some()
    }

    // Match the exact loop form only after checking the frontend's source-local
    // completion witness. We don't infer drop points from the jump's syntax.
    fn mixed_constructor_arm(&self, arm: StatementId, continuing: bool) -> bool {
        let ast = self.inputs.parsed.ast();
        let test = || {
            let Statement::ControlBody { elements } = ast.statements().get(arm).ok()?.payload()
            else {
                return None;
            };
            let [loop_id, tail] = elements.as_slice() else {
                return None;
            };
            let Statement::Loop { body, .. } = ast.statements().get(*loop_id).ok()?.payload()
            else {
                return None;
            };
            let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
                return None;
            };
            let [jump] = elements.as_slice() else {
                return None;
            };
            let Statement::Expression { expression: jump } =
                ast.statements().get(*jump).ok()?.payload()
            else {
                return None;
            };
            let Statement::Expression { expression: tail } =
                ast.statements().get(*tail).ok()?.payload()
            else {
                return None;
            };
            let kind = ast.expressions().get(*jump).ok()?.payload();
            let expected = match kind {
                Expression::Return { value: None, .. } => !continuing,
                Expression::Break { .. } => continuing,
                _ => false,
            };
            (expected
                && self
                    .inputs
                    .typed
                    .loop_falls_through(UnitStatementId::new(self.inputs.source_unit, *loop_id))
                    == Some(continuing)
                && matches!(
                    ast.expressions().get(*tail).ok()?.payload(),
                    Expression::Literal(LiteralKind::Integer(_))
                ))
            .then_some(())
        };
        test().is_some()
    }
}
