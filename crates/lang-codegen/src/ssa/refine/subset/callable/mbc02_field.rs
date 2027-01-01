use super::*;

impl Checker<'_, '_> {
    pub(super) fn mbc02_field_print(
        &self,
        call: ExpressionId,
        operand: ExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        matches!(&self.inputs.body, RefineBody::Lambda(thunk)
            if thunk.mbc02_field.as_deref().is_some_and(|proof| proof.call == self.id(call)
                && proof.operand == self.id(operand) && proof.target == parameter))
    }
}
