//! Plan the actual sealed lexical address, without adding generic place admission.
use super::*;
impl DropPlanner<'_, '_> {
    pub(super) fn indexed_lexical_address(
        &mut self,
        member: UnitExpressionId,
        state: &mut ValueState,
    ) -> Result<Option<bool>, OwnershipCheckingError> {
        use super::super::borrow_binding::indexed_lexical;
        let Some(address) = indexed_lexical::address(self.checker, member) else {
            return Ok(None);
        };
        let completed = self.expression(address, DropExpressionUse::Place, state)?;
        if completed {
            indexed_lexical::record_address(&mut self.indexed_lexical_addresses, member, address);
        }
        Ok(Some(completed))
    }
}
