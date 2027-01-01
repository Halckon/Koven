//! Admit completed ordinary direct borrows of caller-owned Result temporaries.
//! The normal builder remains responsible for ending each loan and applying its real drop.
use super::{Checker, RefineBody};
mod named_argument;
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{LoanKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget},
    parser::{Expression, IntegerLiteralKind, LiteralKind, PrefixOperator, Statement},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ExpressionCategory, ParameterMode,
        UnitCallTarget, UnitCallableTarget, UnitTypeKind,
    },
};

impl Checker<'_, '_> {
    pub(super) fn bounded_result_temporary_borrows(&self) -> Option<()> {
        let inputs = self.inputs;
        if !self.unit(inputs.return_type)
            || inputs.function_item.is_none()
            || inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || !inputs.parameters.is_empty()
            || !inputs.modes.is_empty()
            || !inputs.substitutions.is_empty()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
        {
            return None;
        }
        let RefineBody::Block(block) = inputs.body else {
            return None;
        };
        let ast = inputs.parsed.ast();
        let Statement::Block { elements } = ast.statements().get(block).ok()?.payload() else {
            return None;
        };
        if elements.is_empty() {
            return None;
        }
        for statement in elements {
            let Statement::Expression { expression } =
                ast.statements().get(*statement).ok()?.payload()
            else {
                return None;
            };
            self.completed_result_temporary_borrow(*expression)?;
        }
        Some(())
    }

    fn completed_result_temporary_borrow(&self, expression: ExpressionId) -> Option<()> {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let consumer_node = ast.expressions().get(expression).ok()?;
        let Expression::Call { arguments, .. } = consumer_node.payload() else {
            return None;
        };
        let [operand] = arguments.as_slice() else {
            return None;
        };
        let producer_node = ast.expressions().get(operand.value).ok()?;
        let Expression::Call {
            arguments: producer_arguments,
            ..
        } = producer_node.payload()
        else {
            return None;
        };
        let call = self.id(expression);
        let source = self.id(operand.value);
        let consumer = inputs.typed.call(call)?;
        let producer = inputs.typed.call(source)?;
        let ordinary = |descriptor: &lang_frontend::type_checking::UnitCallDescriptor| {
            let id = descriptor.expression();
            let UnitCallTarget::Declaration(declaration) = descriptor.target() else {
                return false;
            };
            descriptor.receiver().is_none()
                && !descriptor.aborts()
                && !descriptor.prints_line()
                && descriptor.text_primitive().is_none()
                && descriptor.instance().type_arguments().is_empty()
                && descriptor.result_source() == CallableResultSource::Owned
                && inputs.owned.call_may_dispatch(id) == Some(true)
                && inputs
                    .source_plan
                    .call_site(inputs.source_token, id)
                    .is_some_and(|site| {
                        site.delegation().is_empty()
                            && site.dispatch_key().is_some_and(|key| {
                                key.target() == UnitCallableTarget::Declaration(declaration)
                                    && !key.is_specialized()
                                    && inputs.function_ids.contains_key(key)
                            })
                    })
        };
        let [mapping] = consumer.arguments() else {
            return None;
        };
        let result = producer.return_type();
        if consumer.expression() != call
            || producer.expression() != source
            || !ordinary(consumer)
            || !ordinary(producer)
            || !self.unit(consumer.return_type())
            || operand.named_prefix.is_some()
            || operand.mode_marker.is_some()
            || mapping.argument_index() != 0
            || mapping.parameter_index() != 0
            || mapping.mode() != ParameterMode::Borrow
            || mapping.category() != ExpressionCategory::Temporary
            || mapping.crosses_thread()
            || mapping.parameter_type() != result
            || inputs.typed.expression_type(source) != Some(result)
            || inputs.typed.expression_category(source) != Some(ExpressionCategory::Temporary)
            || !inputs.owned.call_argument_completed(source)
            || self.copyability_of(result) != lang_frontend::type_checking::Copyability::MoveOnly
        {
            return None;
        }
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = self.kind(result)?
        else {
            return None;
        };
        let [ok, error] = arguments.as_slice() else {
            return None;
        };
        if Some(*declaration) != inputs.names.builtin_result_declaration()
            || inputs.typed.is_resource_type(*error) != Some(false)
        {
            return None;
        }
        let scalar_string = matches!(
            self.kind(*ok),
            Some(UnitTypeKind::Builtin(
                BuiltinType::Int | BuiltinType::Boolean
            ))
        ) && self.string(*error)
            && self.copyability_of(*ok) == Copyability::Copyable
            && self.copyability_of(*error) == Copyability::MoveOnly
            && inputs.typed.is_resource_type(*ok) == Some(false);
        if scalar_string {
            // Independently bind the caller and both ordinary call sites to
            // their already-registered source identities. No new source plan
            // entries or special callable ABI are permitted by this receipt.
            let UnitCallableTarget::Declaration(owner) =
                inputs.source_plan.source(inputs.source_token)?.target()
            else {
                return None;
            };
            let owner_decl = inputs
                .names
                .names()
                .index()
                .declarations()
                .get(owner.index())?;
            if owner_decl.source_unit() != inputs.source_unit
                || Some(owner_decl.root()) != inputs.function_item
            {
                return None;
            }
            for descriptor in [consumer, producer] {
                let UnitCallTarget::Declaration(target) = descriptor.target() else {
                    return None;
                };
                let token = inputs.source_plan.checked_registered_direct_source(
                    owner,
                    inputs.source_token,
                    descriptor.expression(),
                    target,
                )?;
                let key = inputs.source_plan.source(token)?;
                if !inputs.function_ids.contains_key(key) {
                    return None;
                }
            }
        } else {
            // Keep the previous Unit/nonresource ordinary class carrier.
            let (_, type_arguments) = self.class_signature(*error)?;
            if !self.unit(*ok) || !type_arguments.is_empty() {
                return None;
            }
        }
        if producer_arguments.len() != producer.arguments().len() {
            return None;
        }
        for (position, argument) in producer_arguments.iter().enumerate() {
            let mapped = producer.arguments().get(position)?;
            let id = self.id(argument.value);
            let node = ast.expressions().get(argument.value).ok()?;
            let ty = mapped.parameter_type();
            let literal_type = match node.payload() {
                Expression::Literal(LiteralKind::Boolean(_)) => BuiltinType::Boolean,
                Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed)) => {
                    BuiltinType::Int
                }
                Expression::Prefix {
                    operator: PrefixOperator::Minus,
                    operand: literal,
                    ..
                } if scalar_string
                    && matches!(
                        ast.expressions().get(*literal).ok()?.payload(),
                        Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
                    )
                    && inputs.typed.expression_type(self.id(*literal)) == Some(ty) =>
                {
                    BuiltinType::Int
                }
                _ => return None,
            };
            if (argument.named_prefix.is_some()
                && (!scalar_string || self.named_singleton_result_argument(source).is_none()))
                || argument.mode_marker.is_some()
                || mapped.argument_index() != position
                || mapped.parameter_index() != position
                || !matches!(mapped.mode(), ParameterMode::Value | ParameterMode::Borrow)
                || mapped.category() != ExpressionCategory::Temporary
                || mapped.crosses_thread()
                || self.kind(ty) != Some(&UnitTypeKind::Builtin(literal_type))
                || inputs.typed.expression_type(id) != Some(ty)
                || !inputs.owned.call_argument_completed(id)
            {
                return None;
            }
        }
        let index = inputs.drop_index?;
        let loans = inputs.owned.loans();
        let loan = index.exact_call_loan(call, source, loans)?;
        let point = UnitDropPoint::CallReturn(call);
        let ends = inputs.owned.direct_call_loan_ends();
        let [end] = index.direct_call_end_rows(point, ends) else {
            return None;
        };
        let end = ends.get(*end)?;
        let drops = inputs.owned.drops();
        let [drop] = index.emission_rows(point, drops) else {
            return None;
        };
        let drop = drops.get(*drop)?;
        (index.call_loan_count(call, loans) == 1
            && loan.kind() == LoanKind::Shared
            && loan.target() == &UnitLoanTarget::Temporary(source)
            && loan.begin_span() == producer_node.span()
            && loan.end_span() == consumer_node.span()
            && end.loan() == loan
            && end.point() == point
            && end.preceding_drops() == 0
            && end.preceding_call_loan_ends() == 0
            && drop.point() == point
            && drop.target() == UnitDropTarget::Temporary(source)
            && drop.value_origin() == loan.begin_span()
            && !drop.is_conditional_temporary())
        .then_some(())
    }
}
