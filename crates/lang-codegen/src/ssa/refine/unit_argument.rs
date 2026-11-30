//! Admission of a completed direct Unit operand.
use super::*;

impl RefineInputs<'_> {
    pub(super) fn direct_unit_argument(
        &self,
        call: &lang_frontend::type_checking::UnitCallDescriptor,
        argument: UnitExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        self.typed.types().get(parameter) == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            && self
                .typed
                .expression_type(argument)
                .and_then(|ty| self.concrete(ty))
                == Some(parameter)
            && matches!(
                call.target(),
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
            )
            && self.owned.call_argument_completed(argument)
    }
}
