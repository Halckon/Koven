use super::*;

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
                if matches!(self.kind(parameter), Some(UnitTypeKind::Nullable(_))) {
                    demands.push(parameter);
                }
            }
        }
    }
}
