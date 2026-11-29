//! Classify the two exact conditional-loop shapes for a scalar constructor operand.
use super::*;
use lang_frontend::{
    ast::StatementId,
    parser::{LiteralKind, Statement},
    type_checking::{
        BuiltinType, CallableResultSource, UnitCallTarget, UnitExpressionId, UnitStatementId,
    },
};

enum ConstructorArm {
    EarlyReturn,
    LocalBreak,
}

enum ConstructorArms {
    EarlyReturnAndBreak,
    BreakAndBreak,
}

impl Checker<'_, '_> {
    /// This only selects the route; the normal constructor check proves deliveries
    /// and the ordinary control-flow builder emits both actual edges.
    pub(super) fn checked_constructor_arms_route(
        &self,
        construction: UnitExpressionId,
        prefix: UnitExpressionId,
        last: UnitExpressionId,
    ) -> bool {
        matches!(
            self.constructor_arms(construction, prefix, last),
            Some(ConstructorArms::EarlyReturnAndBreak | ConstructorArms::BreakAndBreak)
        )
    }

    fn constructor_arms(
        &self,
        construction: UnitExpressionId,
        prefix: UnitExpressionId,
        last: UnitExpressionId,
    ) -> Option<ConstructorArms> {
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
            let root = self.ungrouped(*condition);
            let condition_type = self.expression_type(*condition)?;
            if !matches!(
                ast.expressions().get(root).ok()?.payload(),
                Expression::Name
            ) || self.kind(condition_type) != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
                || self.expression_type(root) != Some(condition_type)
                || typed.structural_boolean_outcomes(self.id(*condition)) != (true, true)
                || typed.structural_boolean_outcomes(self.id(root)) != (true, true)
            {
                return None;
            }
            let first = self.constructor_arm(*then_branch)?;
            if !matches!(self.constructor_arm(*other)?, ConstructorArm::LocalBreak) {
                return None;
            }
            match first {
                ConstructorArm::EarlyReturn if root == *condition => {
                    Some(ConstructorArms::EarlyReturnAndBreak)
                }
                // Grouping is authorized only on the two continuing edges.
                ConstructorArm::EarlyReturn => None,
                ConstructorArm::LocalBreak => Some(ConstructorArms::BreakAndBreak),
            }
        };
        test()
    }

    // Match the exact loop form only after checking the frontend's source-local
    // completion witness. We don't infer drop points from the jump's syntax.
    fn constructor_arm(&self, arm: StatementId) -> Option<ConstructorArm> {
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
            let (kind, continuing) = match kind {
                Expression::Return { value: None, .. } => (ConstructorArm::EarlyReturn, false),
                Expression::Break { .. } => (ConstructorArm::LocalBreak, true),
                _ => return None,
            };
            (self
                .inputs
                .typed
                .loop_falls_through(UnitStatementId::new(self.inputs.source_unit, *loop_id))
                == Some(continuing)
                && matches!(
                    ast.expressions().get(*tail).ok()?.payload(),
                    Expression::Literal(LiteralKind::Integer(_))
                ))
            .then_some(kind)
        };
        test()
    }
}
