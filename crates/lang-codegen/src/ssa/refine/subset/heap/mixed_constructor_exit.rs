//! Classify the two exact conditional-loop shapes for a scalar constructor operand.
use super::*;
use lang_frontend::{
    ast::StatementId,
    ownership_checking::{
        ConstructionDeliveryKind, LoanKind, UnitConstructionOwnershipPlan, UnitDropPoint,
        UnitLoanTarget,
    },
    parser::{LiteralKind, Statement},
    type_checking::{
        BuiltinType, CallableResultSource, UnitCallTarget, UnitCallableTarget, UnitExpressionId,
        UnitStatementId,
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
        plan: &UnitConstructionOwnershipPlan,
        prefix: UnitExpressionId,
        last: UnitExpressionId,
    ) -> bool {
        matches!(
            self.constructor_arms(plan, prefix, last),
            Some(ConstructorArms::EarlyReturnAndBreak | ConstructorArms::BreakAndBreak)
        )
    }

    fn constructor_arms(
        &self,
        plan: &UnitConstructionOwnershipPlan,
        prefix: UnitExpressionId,
        last: UnitExpressionId,
    ) -> Option<ConstructorArms> {
        let construction = plan.construction();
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
            let named = matches!(
                ast.expressions().get(root).ok()?.payload(),
                Expression::Name
            );
            if self.kind(condition_type) != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
                || self.expression_type(root) != Some(condition_type)
                || typed.structural_boolean_outcomes(self.id(*condition)) != (true, true)
                || typed.structural_boolean_outcomes(self.id(root)) != (true, true)
                || typed.expression_falls_through(self.id(*condition)) != Some(true)
                || typed.expression_falls_through(self.id(root)) != Some(true)
            {
                return None;
            }
            let first = self.constructor_arm(*then_branch)?;
            if !matches!(self.constructor_arm(*other)?, ConstructorArm::LocalBreak) {
                return None;
            }
            // Construction operands use their own delivery plan, not the
            // completed-ordinary-call-argument table.
            let prefix_delivered = matches!(plan.deliveries(), [first, _]
                if first.construction() == construction
                    && first.argument() == prefix
                    && first.evaluation_index() == 0
                    && first.parameter_index() == 0
                    && first.kind() == ConstructionDeliveryKind::DeliverTemporary);
            match first {
                ConstructorArm::EarlyReturn
                    if named
                        || (root == *condition
                            && inputs.owned.call_may_dispatch(prefix) == Some(true)
                            && prefix_delivered
                            && self
                                .constructor_direct_selector(root, condition_type)
                                .is_some()) =>
                {
                    Some(ConstructorArms::EarlyReturnAndBreak)
                }
                ConstructorArm::LocalBreak if named => Some(ConstructorArms::BreakAndBreak),
                _ => None,
            }
        };
        test()
    }

    /// A direct Boolean selector may run while the earlier constructor scalar
    /// waits. A Borrow formal needs the exact short shared root loan and its
    /// CallReturn end, before the Boolean can select either constructor edge.
    fn constructor_direct_selector(
        &self,
        expression: ExpressionId,
        boolean: UnitTypeId,
    ) -> Option<()> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let id = |expr| self.id(expr);
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(expression).ok()?.payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let source = argument.value;
        let symbol = self.reference(source)?;
        if !type_arguments.is_empty()
            || !matches!(
                ast.expressions().get(*callee).ok()?.payload(),
                Expression::Name
            )
            || !matches!(
                ast.expressions().get(source).ok()?.payload(),
                Expression::Name
            )
            || argument.named_prefix.is_some()
            || argument.mode_marker.is_some()
            || self.parameter_mode(symbol) != Some(ParameterMode::Value)
            || self.expression_type(source) != Some(boolean)
            || !inputs.owned.call_argument_completed(id(source))
            || inputs.owned.call_may_dispatch(id(expression)) != Some(true)
        {
            return None;
        }
        let selector = inputs.typed.call(id(expression))?;
        let UnitCallTarget::Declaration(declaration) = selector.target() else {
            return None;
        };
        let [mapped] = selector.arguments() else {
            return None;
        };
        let site = inputs
            .source_plan
            .call_site(inputs.source_token, id(expression))?;
        let key = site.dispatch_key()?;
        if selector.receiver().is_some()
            || selector.aborts()
            || selector.result_source() != CallableResultSource::Owned
            || selector.return_type() != boolean
            || !selector.instance().type_arguments().is_empty()
            || !matches!(mapped.mode(), ParameterMode::Value | ParameterMode::Borrow)
            || mapped.parameter_type() != boolean
            || mapped.argument_index() != 0
            || mapped.parameter_index() != 0
            || mapped.crosses_thread()
            || !site.delegation().is_empty()
            || key.is_specialized()
            || key.target() != UnitCallableTarget::Declaration(declaration)
            || !inputs.function_ids.contains_key(key)
        {
            return None;
        }
        let index = inputs.drop_index?;
        let call = id(expression);
        let source = id(source);
        let return_point = UnitDropPoint::CallReturn(call);
        let ends = inputs.owned.direct_call_loan_ends();
        let loans = inputs.owned.loans();
        for point in [
            UnitDropPoint::AfterExpression(source),
            return_point,
            UnitDropPoint::AfterExpression(call),
        ] {
            if !index.emission_rows(point, inputs.owned.drops()).is_empty()
                || (point != return_point && !index.direct_call_end_rows(point, ends).is_empty())
            {
                return None;
            }
        }
        match mapped.mode() {
            ParameterMode::Value if index.direct_call_end_count(call, ends) == 0 => return Some(()),
            ParameterMode::Borrow => {}
            _ => return None,
        }
        let [end] = index.direct_call_end_rows(return_point, ends) else {
            return None;
        };
        let end = ends.get(*end)?;
        let loan = index.exact_call_loan(call, source, loans)?;
        if index.call_loan_count(call, loans) != 1
            || index.direct_call_end_count(call, ends) != 1
            || loan.kind() != LoanKind::Shared
            || !matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == symbol)
            || end.loan() != loan
            || end.point() != return_point
            || end.preceding_drops() != 0
        {
            return None;
        }
        Some(())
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
