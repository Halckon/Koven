//! Immediate invocation of one actual returned owner, with its existing
//! checked normal and interrupted-argument retirement facts.
use super::*;
use crate::ssa::lowering_support::callable_instances::CallableKey;
use lang_frontend::{
    ownership_checking::{
        OwnershipBindingKind, UnitCallableOrigin, UnitClosureCaptureSource, UnitDropFact,
        UnitDropPoint, UnitDropTarget, UnitLoanTarget, UnitValueDeliveryKind,
        UnitValueDeliverySource,
    },
    parser::{FunctionBody, FunctionForm, IntegerLiteralKind, Item, LiteralKind, Statement},
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, UnitCallableTarget,
        UnitConstructionTarget,
    },
};

impl Checker<'_, '_> {
    // Ordinary emission already evaluates the callee once before the argument,
    // registers its MoveOnly temporary and invokes/drops it by the published
    // point. This gate adds no callable ABI, synthetic owner or early cleanup.
    pub(super) fn direct_factory_callee(
        &mut self,
        call: UnitExpressionId,
        factory: ExpressionId,
        values: &[ExpressionId],
    ) -> bool {
        let Some(early) = self.direct_factory_retirement(call, factory, values) else {
            return false;
        };
        if !self.callable_value_expr(factory) {
            return false;
        }
        if let Some((transfer, drop)) = early {
            self.scoped_transfer_drops
                .insert((transfer, self.id(factory)), drop);
        }
        true
    }

    fn direct_factory_retirement(
        &self,
        call: UnitExpressionId,
        factory: ExpressionId,
        values: &[ExpressionId],
    ) -> Option<Option<(UnitExpressionId, UnitDropFact)>> {
        let inputs = self.inputs;
        let typed = inputs.typed;
        let owned = inputs.owned;
        let ast = inputs.parsed.ast();
        let index = inputs.drop_index?;
        let factory_id = self.id(factory);
        let [value] = *values else { return None };
        let value = self.id(value);
        let int = typed.types().builtin(BuiltinType::Int)?;
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(call.expression()).ok()?.payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let outer = typed.call(call)?;
        let [mapped] = outer.arguments() else {
            return None;
        };
        if !index.is_factory_initializer(call, inputs.parsed)
            || *callee != factory
            || self.id(argument.value) != value
            || !type_arguments.is_empty()
            || argument.mode_marker.is_some()
            || argument.named_prefix.is_some()
            || outer.target() != UnitCallTarget::FunctionValue
            || outer.receiver().is_some()
            || outer.aborts()
            || outer.result_source() != CallableResultSource::Owned
            || outer.return_type() != int
            || typed.expression_type(value) != Some(int)
            || mapped.argument_index() != 0
            || mapped.parameter_index() != 0
            || mapped.mode() != ParameterMode::Borrow
            || mapped.parameter_type() != int
            || mapped.category() != ExpressionCategory::Temporary
            || mapped.crosses_thread()
            || !owned.call_site_was_entered(call)
            || owned.call_may_dispatch(call) != Some(true)
            || !owned.call_argument_completed(value)
        {
            return None;
        }
        let transfer = self.factory_argument_transfer(value.expression(), int)?;

        let info = typed.call(factory_id)?;
        let UnitCallTarget::Declaration(declaration) = info.target() else {
            return None;
        };
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(factory).ok()?.payload()
        else {
            return None;
        };
        let [input] = arguments.as_slice() else {
            return None;
        };
        let input_id = self.id(input.value);
        let [mapping] = info.arguments() else {
            return None;
        };
        let declaration_row = inputs
            .names
            .names()
            .index()
            .declarations()
            .get(declaration.index())?;
        let signature = typed.signatures().declaration(declaration)?.callable()?;
        let [formal] = signature.parameters() else {
            return None;
        };
        let UnitTypeKind::Function {
            parameters,
            return_type,
            ..
        } = typed.types().get(info.return_type())?
        else {
            return None;
        };
        let [parameter] = parameters.as_slice() else {
            return None;
        };
        if declaration_row.id() != declaration
            || declaration_row.source_unit() != inputs.source_unit
            || info.receiver().is_some()
            || info.aborts()
            || info.result_source() != CallableResultSource::Owned
            || !type_arguments.is_empty()
            || !info.instance().type_arguments().is_empty()
            || input.mode_marker.is_some()
            || input.named_prefix.is_some()
            || mapping.argument_index() != 0
            || mapping.parameter_index() != 0
            || mapping.mode() != ParameterMode::Value
            || mapping.category() != ExpressionCategory::Temporary
            || mapping.crosses_thread()
            || signature.receiver().is_some()
            || !signature.type_parameters().is_empty()
            || signature.return_type() != info.return_type()
            || formal.mode() != ParameterMode::Value
            || formal.ty() != mapping.parameter_type()
            || parameter.mode() != ParameterMode::Borrow
            || parameter.ty() != int
            || *return_type != int
            || typed.expression_type(factory_id) != Some(info.return_type())
            || typed.expression_category(factory_id) != Some(ExpressionCategory::Temporary)
            || self.copyability_of(info.return_type()) != Copyability::MoveOnly
            || owned.callable_origin(factory_id)?.origin()
                != UnitCallableOrigin::FactoryResult(factory_id)
            || !owned.call_site_was_entered(factory_id)
            || owned.call_may_dispatch(factory_id) != Some(true)
            || !owned.call_argument_completed(input_id)
        {
            return None;
        }

        let constructor = typed.construction(input_id)?;
        if !matches!(constructor.target(), UnitConstructionTarget::Nominal(_))
            || constructor.result_type() != formal.ty()
            || typed.expression_type(input_id) != Some(formal.ty())
            || self.copyability_of(formal.ty()) != Copyability::MoveOnly
            || typed.expression_falls_through(input_id) != Some(true)
        {
            return None;
        }
        let (_, syntax, _) =
            crate::ssa::unit_lower::unwrap_modified(inputs.parsed, declaration_row.root()).ok()?;
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body:
                        FunctionBody::Expression {
                            expression: lambda, ..
                        },
                    ..
                },
            ..
        } = syntax
        else {
            return None;
        };
        let lambda = self.id(lambda);
        if !matches!(
            ast.expressions().get(lambda.expression()).ok()?.payload(),
            Expression::Lambda { .. }
        ) || typed.expression_type(lambda) != Some(info.return_type())
            || !owned.closure(lambda)?.move_owned()
        {
            return None;
        }

        let (factory_token, key, returned) = inputs
            .source_plan
            .direct_callable_return_at(inputs.source_token, factory_id)?;
        if key.target() != UnitCallableTarget::Declaration(declaration)
            || key.is_specialized()
            || returned.function_type() != info.return_type()
            || inputs.source_plan.callable(returned.callable())
                != Some(&CallableKey::Lambda {
                    owner: factory_token,
                    expression: lambda,
                })
            || self.callable_ssa_type(factory).is_none()
        {
            return None;
        }
        let captures = owned.captures();
        let [capture] = index.factory_capture_rows(lambda, captures) else {
            return None;
        };
        let capture = captures.get(*capture)?;
        if capture.mode() != ClosureCaptureMode::Owned
            || capture.effect() != ClosureCaptureEffect::Move
            || capture.source() != UnitClosureCaptureSource::Symbol(formal.symbol()?)
            || capture.ty() != formal.ty()
        {
            return None;
        }
        let deliveries = owned.value_deliveries();
        let [delivery] = index.value_delivery_rows(factory_id, deliveries) else {
            return None;
        };
        let delivery = deliveries.get(*delivery)?;
        if delivery.argument() != input_id
            || delivery.kind() != UnitValueDeliveryKind::Temporary
            || delivery.source() != &UnitValueDeliverySource::Temporary(input_id)
            || delivery.span() != ast.expressions().get(input.value).ok()?.span()
            || delivery.parameter_span() != Some(formal.span())
        {
            return None;
        }

        // Authenticated rows are the authority for actual cleanup. Check every
        // retirement of this precise owner, not span containment or end_span.
        let loan = index.exact_call_loan(call, value, owned.loans())?;
        if index.call_loan_count(call, owned.loans()) != 1
            || loan.kind() != LoanKind::Shared
            || loan.target() != &UnitLoanTarget::Temporary(value)
        {
            return None;
        }
        let drops = owned.drops();
        if !index.factory_temporary_rows(input_id, drops).is_empty() {
            return None; // The constructor was delivered, not a remaining caller owner.
        }
        let rows = index.factory_temporary_rows(factory_id, drops);
        if rows.len() != 1 + usize::from(transfer.is_some()) {
            return None;
        }
        let normal = UnitDropPoint::CallReturn(call);
        let check_row = |point| -> Option<UnitDropFact> {
            let [ordinal] = index.emission_rows(point, drops) else {
                return None;
            };
            if !rows.contains(ordinal) {
                return None;
            }
            let drop = *drops.get(*ordinal)?;
            (drop.point() == point
                && drop.target() == UnitDropTarget::Temporary(factory_id)
                && drop.value_origin() == ast.expressions().get(factory).ok()?.span()
                && !drop.is_conditional_temporary())
            .then_some(drop)
        };
        check_row(normal)?;
        let early = match transfer {
            Some(transfer) => Some((
                transfer,
                check_row(UnitDropPoint::ControlTransfer(transfer))?,
            )),
            None => None,
        };
        Some(early)
    }

    // Match only the admitted literal argument or its bounded bare-Return arm.
    // Return the actual transfer identity; no span-based discovery.
    fn factory_argument_transfer(
        &self,
        value: ExpressionId,
        int: UnitTypeId,
    ) -> Option<Option<UnitExpressionId>> {
        let ast = self.inputs.parsed.ast();
        let typed = self.inputs.typed;
        let literal = |id| {
            matches!(
                ast.expressions().get(id).ok().map(|row| row.payload()),
                Some(Expression::Literal(LiteralKind::Integer(
                    IntegerLiteralKind::Unsuffixed
                )))
            ) && typed.expression_type(self.id(id)) == Some(int)
                && typed.expression_falls_through(self.id(id)) == Some(true)
        };
        if literal(value) {
            return Some(None);
        }
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = ast.expressions().get(value).ok()?.payload()
        else {
            return None;
        };
        if !matches!(
            ast.expressions().get(*condition).ok()?.payload(),
            Expression::Name
        ) {
            return None;
        }
        let flag = self.reference(*condition)?;
        if self.inputs.parameters.as_slice() != [flag]
            || self.inputs.modes.as_slice() != [ParameterMode::Borrow]
            || flag.source_unit() != self.inputs.source_unit
            || self.inputs.owned.binding_kind(flag) != Some(OwnershipBindingKind::Shared)
            || self.symbol_type(flag) != typed.types().builtin(BuiltinType::Boolean)
        {
            return None;
        }
        let single = |statement| {
            let (Statement::Block { elements } | Statement::ControlBody { elements }) =
                ast.statements().get(statement).ok()?.payload()
            else {
                return None;
            };
            let [only] = elements.as_slice() else {
                return None;
            };
            let Statement::Expression { expression } = ast.statements().get(*only).ok()?.payload()
            else {
                return None;
            };
            Some(*expression)
        };
        let returned = single(*then_branch)?;
        (matches!(
            ast.expressions().get(returned).ok()?.payload(),
            Expression::Return { value: None, .. }
        ) && typed.expression_falls_through(self.id(returned)) == Some(false)
            && literal(single(*other)?))
        .then_some(Some(self.id(returned)))
    }
}
