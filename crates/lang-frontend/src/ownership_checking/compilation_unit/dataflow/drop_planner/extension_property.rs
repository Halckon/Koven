//! Drop planning for trusted extension property member accesses lowered as calls.

use super::*;

impl<'a, 'checker> DropPlanner<'a, 'checker> {
    pub(super) fn extension_property_call(
        &mut self,
        id: ExpressionId,
        receiver: ExpressionId,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        let mut borrowed_roots = Vec::new();
        if let Some(place) = self.checker.borrowed_operand_place(receiver)? {
            if !self.expression(receiver, DropExpressionUse::Place, state)? {
                return Ok(false);
            }
            if state.position(place.root()).is_some() {
                borrowed_roots.push(place.root());
                state.pending_borrows.push((id, place.root()));
                self.hold_pending_capture_borrows(id, receiver, Some(place.root()), state);
            }
        } else {
            if !self.expression(receiver, DropExpressionUse::Place, state)? {
                return Ok(false);
            }
            if let Some(temporary) = self
                .checker
                .temporary_expression_origin(receiver)?
                .map(UnitExpressionId::expression)
                .filter(|temporary| self.is_move_only_temporary(*temporary))
            {
                let origin = self
                    .checker
                    .parsed
                    .ast()
                    .expressions()
                    .get(temporary)?
                    .span();
                self.hold_pending_capture_borrows(id, receiver, None, state);
                self.register_pending_temporary(id, temporary, origin, false, state)?;
            }
        }
        self.finish_call_borrows(id, &mut borrowed_roots, state);
        self.finish_direct_call_loans(id, state);
        self.finish_pending_temporaries(id, PlannerDropPoint::CallReturn(id), state);
        for root in borrowed_roots {
            if !self.liveness.expression_after[id.index()].contains(&root) {
                self.drop_named_asap(PlannerDropPoint::CallReturn(id), root, state);
            }
        }
        Ok(true)
    }
}
