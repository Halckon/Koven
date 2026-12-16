use super::*;
use lang_frontend::type_checking::UnitCallDescriptor;

impl Checker<'_, '_> {
    /// Completed operands can require storage even if there is no callee instance.
    pub(in crate::ssa::refine::subset) fn demand_prefix_nullable_arguments(
        &self,
        id: UnitExpressionId,
        expression: &Expression,
        demands: &mut Vec<UnitTypeId>,
    ) {
        if self.inputs.owned.call_may_dispatch(id) != Some(false) {
            return;
        }
        let (Some(call), Expression::Call { arguments, .. }) =
            (self.inputs.typed.call(id), expression)
        else {
            return;
        };
        for argument in call.arguments() {
            if arguments
                .get(argument.argument_index())
                .is_some_and(|operand| {
                    self.inputs
                        .owned
                        .call_argument_completed(self.id(operand.value))
                })
            {
                let parameter = self.c(argument.parameter_type());
                if matches!(self.kind(parameter), Some(UnitTypeKind::Nullable(_)))
                    || (argument.mode() == ParameterMode::Borrow && self.unit(parameter))
                {
                    demands.push(parameter);
                }
            }
        }
    }
    pub(in crate::ssa::refine::subset) fn is_extension_call(
        &self,
        descriptor: &lang_frontend::type_checking::UnitCallDescriptor,
    ) -> bool {
        match descriptor.target() {
            UnitCallTarget::Declaration(id) => self
                .inputs
                .typed
                .signatures()
                .declaration(id)
                .and_then(|signature| signature.callable())
                .is_some_and(|callable| {
                    callable.range_extension().is_some() || callable.trusted_extension().is_some()
                }),
            _ => false,
        }
    }

    pub(in crate::ssa::refine::subset) fn named_nothing_call(
        &self,
        call: &UnitCallDescriptor,
    ) -> bool {
        matches!(
            call.target(),
            UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
        ) && !call.aborts()
            && self.nothing(self.c(call.return_type()))
    }
}
