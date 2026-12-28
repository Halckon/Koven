//! Read and retire a discarded owned temporary without transferring ownership.
use super::*;

impl<'a, 'checker> DropPlanner<'a, 'checker> {
    /// A discarded expression or a type-test operand is read without transferring
    /// ownership. A normally produced temporary dies after that read.
    pub(super) fn read_and_drop_temporary(
        &mut self,
        expression: ExpressionId,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        let continues = self.expression(expression, DropExpressionUse::Read, state)?;
        if continues && self.is_move_only_temporary(expression) {
            let span = self
                .checker
                .parsed
                .ast()
                .expressions()
                .get(expression)?
                .span();
            self.push_fact(PlannerDropFact::new(
                PlannerDropPoint::AfterExpression(expression),
                PlannerDropTarget::Temporary(expression),
                span,
            ));
        }
        Ok(continues)
    }
}
