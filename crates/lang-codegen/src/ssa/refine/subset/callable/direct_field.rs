//! Test-only exact direct-field invocation gate.
use super::{Checker, ExpressionId, UnitCallTarget, UnitExpressionId};
use lang_frontend::type_checking::UnitCallDescriptor;

impl Checker<'_, '_> {
    pub(super) fn direct_field_invoke(
        &mut self,
        id: UnitExpressionId,
        descriptor: &UnitCallDescriptor,
        callee: ExpressionId,
        values: &[ExpressionId],
    ) -> Option<bool> {
        let (field, _) = self.inputs.direct_field()?;
        if id != field.source.invoke {
            return None;
        }
        let request = field.source;
        let supported = descriptor.target() == UnitCallTarget::FunctionValue
            && descriptor.receiver().is_none()
            && values.is_empty()
            && self.id(callee) == request.projection
            && self.known.contains(&request.holder)
            && self.owned_proof(request.holder);
        self.has_function_value_call |= supported;
        self.migrated |= supported;
        Some(supported)
    }
}
