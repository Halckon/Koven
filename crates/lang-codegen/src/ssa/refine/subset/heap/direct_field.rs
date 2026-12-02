//! Direct borrowed scalar reads through the imported owner.
use super::*;
use lang_frontend::parser::Statement;

impl Checker<'_, '_> {
    /// `field` is a field of the plain class `owner`.
    /// An ordinary scalar getter can read directly through its sole imported loan.
    /// The usual projection check still validates the field and receiver layout.
    pub(super) fn direct_borrowed_scalar_field(
        &self,
        expression: ExpressionId,
        receiver: UnitAggregateProjectionReceiver,
        owner: UnitTypeId,
        field: UnitTypeId,
    ) -> bool {
        let inputs = self.inputs;
        let UnitAggregateProjectionReceiver::Expression(receiver) = receiver else {
            return false;
        };
        let [parameter] = inputs.parameters.as_slice() else {
            return false;
        };
        // An explicit Return wrapper projects exactly the same physical
        // field as an expression body, with no extra statement or operation.
        let direct_return = match inputs.body {
            super::super::RefineBody::Expression(body) => body == expression,
            super::super::RefineBody::Block(body) => (|| {
                let ast = inputs.parsed.ast();
                let Statement::Block { elements } = ast.statements().get(body).ok()?.payload()
                else {
                    return None;
                };
                let [only] = elements.as_slice() else {
                    return None;
                };
                let Statement::Expression {
                    expression: returned,
                } = ast.statements().get(*only).ok()?.payload()
                else {
                    return None;
                };
                matches!(ast.expressions().get(*returned).ok()?.payload(),
                    Expression::Return { value: Some(value), .. } if *value == expression)
                .then_some(())
            })()
            .is_some(),
            super::super::RefineBody::Lambda(_) => false,
        };
        inputs.function_item.is_some()
            && inputs.receiver.is_none()
            && inputs.static_self.is_none()
            && inputs.borrow_return.is_none()
            && inputs.carrier_return.is_none()
            && inputs.substitutions.is_empty()
            && direct_return
            && inputs.modes.as_slice() == [ParameterMode::Borrow]
            && inputs.owned.binding_kind(*parameter) == Some(OwnershipBindingKind::Shared)
            && receiver.source_unit() == inputs.source_unit
            && self.reference(self.ungrouped(receiver.expression())) == Some(*parameter)
            && self.symbol_type(*parameter) == Some(owner)
            && inputs.typed.is_resource_type(owner) == Some(false)
            && matches!(
                self.kind(owner),
                Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty()
            )
            && self.scalar(field)
            && inputs.return_type == field
    }
}
