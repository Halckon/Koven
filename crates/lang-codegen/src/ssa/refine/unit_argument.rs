//! Admission of a completed Unit operand on an ordinary call.
use super::*;

impl RefineInputs<'_> {
    pub(super) fn completed_unit_argument(
        &self,
        call: &lang_frontend::type_checking::UnitCallDescriptor,
        argument: UnitExpressionId,
        parameter: UnitTypeId,
        mode: ParameterMode,
    ) -> bool {
        // Unit? uses the ordinary nullable adapter after materializing its Unit payload.
        let (payload, nullable) = match self.typed.types().get(parameter) {
            Some(UnitTypeKind::Nullable(inner)) => (*inner, true),
            _ => (parameter, false),
        };
        mode != ParameterMode::Inout
            && self.typed.types().get(payload) == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            && self
                .typed
                .expression_type(argument)
                .and_then(|ty| self.concrete(ty))
                == Some(payload)
            && self.owned.call_argument_completed(argument)
            && match call.target() {
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_) => self
                    .source_plan
                    .call_site(self.source_token, call.expression())
                    .is_some_and(|site| {
                        self.owned.call_may_dispatch(call.expression())
                            == Some(site.dispatch_key().is_some())
                    }),
                // Bare Unit is borrow-only here. Unit? already has a by-value storage ABI.
                UnitCallTarget::FunctionValue => {
                    (mode == ParameterMode::Borrow || nullable)
                        && self.owned.call_may_dispatch(call.expression()).is_some()
                }
                UnitCallTarget::External(_) => false,
            }
    }
}
