//! Delivery and cleanup on a returning owner-loop path.
use super::*;

impl DropPlanner<'_, '_> {
    // The terminal observer uses the same active body catalog and lexical boundary as traversal.
    fn open_return_context(&self) -> Option<bool> {
        let transaction = self.owner_loop.as_ref()?;
        if !transaction.replacing.as_ref()?.is_returning() || self.owner_branch_depth != 0 {
            return None;
        }
        match &transaction.active {
            Some((identity, boundary)) => (self.owner_controls.is_current(UnitStatementId::new(
                self.checker.source_unit,
                transaction.statement,
            )) && self.loop_boundaries.as_slice() == [*boundary]
                && self.scope_depth == boundary + 1
                && transaction.completed.is_none()
                && self.owner_observation.as_ref().is_some_and(|observation| {
                    observation.status == UnitOwnerObservationStatus::Complete
                        && std::sync::Arc::ptr_eq(identity, &observation.identity)
                }))
            .then_some(true),
            None => (self.owner_controls.balanced()
                && self.loop_boundaries.is_empty()
                && self.scope_depth == 1)
                .then_some(false),
        }
    }
    pub(in super::super::super) fn take_open_loop_return(
        &mut self,
        expression: ExpressionId,
        value: Option<&OwnedValue>,
    ) {
        self.take_normal_return(expression, value);
        if self.open_return_context().is_none() {
            return;
        }
        let transaction = self.owner_loop.as_mut().expect("checked open loop");
        let identity = transaction.active.as_ref().map(|(identity, _)| identity);
        transaction
            .replacing
            .as_mut()
            .expect("checked prefix")
            .return_take(self.checker.unit_expression(expression), value, identity);
    }
    pub(in super::super::super) fn deliver_open_loop_return(
        &mut self,
        expression: ExpressionId,
        payload: ExpressionId,
        owner: Option<&UnitOwnerId>,
        state: &ValueState,
    ) {
        self.deliver_normal_return(expression, payload, state);
        let Some(body) = self.open_return_context() else {
            return;
        };
        self.owner_loop
            .as_mut()
            .expect("checked open loop")
            .replacing
            .as_mut()
            .expect("checked prefix")
            .return_deliver(
                self.checker.unit_expression(expression),
                self.checker.unit_expression(payload),
                owner,
                state,
                body,
            );
    }
    pub(in super::super::super) fn finish_open_loop_return(
        &mut self,
        expression: ExpressionId,
        state: &ValueState,
    ) {
        self.finish_normal_return(expression, state);
        let Some(body) = self.open_return_context() else {
            return;
        };
        let transaction = self.owner_loop.as_mut().expect("checked open loop");
        if let Some(value) = transaction
            .replacing
            .as_mut()
            .expect("checked prefix")
            .return_cleanup(self.checker.unit_expression(expression), state, body)
            && transaction.replace_result.is_none()
        {
            transaction.replace_result = Some(value);
        }
    }
}
