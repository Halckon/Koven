//! Classify the two exact conditional-loop shapes for a scalar constructor operand.
use super::super::source_function_identity::source_function_item;
use super::*;
use crate::ssa::refine::RefineBody;
use lang_frontend::{
    ast::StatementId,
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{
        ConstructionDeliveryKind, LoanKind, OwnershipBindingKind, UnitConstructionOwnershipPlan,
        UnitDropPoint, UnitLoanTarget,
    },
    parser::{LiteralKind, Statement},
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, UnitCallTarget, UnitCallableTarget,
        UnitExpressionId, UnitStatementId,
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
        let source_mode = self.parameter_mode(symbol)?;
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
            || !matches!(source_mode, ParameterMode::Value | ParameterMode::Borrow)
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
        let call = id(expression);
        let source = id(source);
        // Preserve the old owned/value route. The imported route requires
        // exactly one authenticated incoming shared Boolean formal and the
        // selected ordinary Borrow formal, never a local or captured alias.
        let imported_formal = if source_mode == ParameterMode::Borrow {
            if mapped.mode() != ParameterMode::Borrow
                || mapped.category() != ExpressionCategory::Place
                || inputs.typed.expression_category(source) != Some(ExpressionCategory::Place)
                || !inputs.owned.call_site_was_entered(call)
            {
                return None;
            }
            Some(self.imported_constructor_selector_formal(symbol, boolean, declaration)?)
        } else {
            None
        };
        let index = inputs.drop_index?;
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
            || imported_formal.is_some_and(|formal| {
                loan.parameter_span() != Some(formal)
                    || ast
                        .expressions()
                        .get(source.expression())
                        .ok()
                        .map(|node| node.span())
                        != Some(loan.begin_span())
                    || end.preceding_call_loan_ends() != 0
            })
        {
            return None;
        }
        Some(())
    }

    // Authenticate the actual caller and selected target, using existing
    // source/dispatch indices (not a compilation-unit scan).
    fn imported_constructor_selector_formal(
        &self,
        symbol: UnitSymbolId,
        boolean: UnitTypeId,
        selected: lang_frontend::name_resolution::DeclarationId,
    ) -> Option<lang_frontend::source::Span> {
        let inputs = self.inputs;
        let key = inputs.source_plan.source(inputs.source_token)?;
        let UnitCallableTarget::Declaration(caller) = key.target() else {
            return None;
        };
        let records = inputs.names.names().index().declarations();
        let record = records.get(caller.index())?;
        let selected_record = records.get(selected.index())?;
        if record.id() != caller
            || record.kind() != SymbolKind::Function
            || record.source_unit() != inputs.source_unit
            || record.name_span().source_id() != inputs.parsed.source_id()
            || selected_record.id() != selected
            || selected_record.kind() != SymbolKind::Function
            || selected_record.source_unit() != inputs.source_unit
            || selected_record.name_span().source_id() != inputs.parsed.source_id()
            || key.is_specialized()
            || key.static_self().is_some()
            || key.deinit_owner().is_some()
            || !inputs.substitutions.is_empty()
            || inputs.static_self.is_some()
            || inputs.receiver.is_some()
            || inputs.parameters.as_slice() != [symbol]
            || inputs.modes.as_slice() != [ParameterMode::Borrow]
            || inputs.owned.binding_kind(symbol) != Some(OwnershipBindingKind::Shared)
            || inputs.typed.symbol_type(symbol) != Some(boolean)
            || !matches!(inputs.body, RefineBody::Block(_))
            || source_function_item(
                inputs.parsed,
                record.root(),
                record.name_span(),
                inputs.function_item?,
                &inputs.body,
            )?
        {
            return None;
        }
        let signature = inputs.typed.signatures().declaration(caller)?.callable()?;
        let [incoming] = signature.parameters() else {
            return None;
        };
        if !signature.has_body()
            || signature.target() != key.target()
            || signature.name_span() != record.name_span()
            || signature.receiver().is_some()
            || signature.extension_receiver_symbol().is_some()
            || !signature.type_parameters().is_empty()
            || signature.return_type() != inputs.return_type
            || signature.result_source() != CallableResultSource::Owned
            || incoming.symbol() != Some(symbol)
            || incoming.mode() != ParameterMode::Borrow
            || incoming.ty() != boolean
        {
            return None;
        }
        let target = inputs
            .typed
            .signatures()
            .declaration(selected)?
            .callable()?;
        let [formal] = target.parameters() else {
            return None;
        };
        if !target.has_body()
            || target.target() != UnitCallableTarget::Declaration(selected)
            || target.name_span() != selected_record.name_span()
            || target.receiver().is_some()
            || target.extension_receiver_symbol().is_some()
            || !target.type_parameters().is_empty()
            || target.return_type() != boolean
            || target.result_source() != CallableResultSource::Owned
            || formal.mode() != ParameterMode::Borrow
            || formal.ty() != boolean
            || formal.symbol().is_none()
        {
            return None;
        }
        Some(formal.span())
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
