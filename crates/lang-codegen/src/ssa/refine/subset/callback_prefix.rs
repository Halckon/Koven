use super::*;

impl Checker<'_, '_> {
    pub(super) fn callback_prefix(
        &mut self,
        expression: ExpressionId,
        values: &[ExpressionId],
    ) -> bool {
        let call = self.id(expression);
        let Some(receipt) = self.inputs.owned.callback_cleanup(call) else {
            return false;
        };
        let (owner, split, first, scalar, exit) = receipt.points();
        let early = receipt.terminals().1.map(|item| item.flat_drop());
        let arms = receipt.arms();
        if owner != call
            || values != [first.expression(), scalar.expression()]
            || [split, first, scalar]
                .iter()
                .any(|item| item.source_unit() != self.inputs.source_unit)
        {
            return false;
        }
        let Ok(node) = self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(split.expression())
        else {
            return false;
        };
        let Expression::If { condition, .. } = node.payload() else {
            return false;
        };
        let ok = self.expression(*condition)
            && arms.into_iter().all(|(formation, _)| {
                formation.source_unit() == self.inputs.source_unit
                    && self.callable_argument(formation.expression())
            })
            && self.expression(scalar.expression());
        if ok {
            match (exit, early) {
                (Some(exit), Some(drop)) => {
                    self.callback_transfer_drops.insert((exit, first), drop);
                }
                (None, None) => {}
                _ => return false,
            }
        }
        self.migrated |= ok;
        ok
    }

    pub(super) fn scoped_temporary_transfer(
        &self,
        fact: &lang_frontend::ownership_checking::UnitDropFact,
        expression: UnitExpressionId,
        transfer: UnitExpressionId,
    ) -> bool {
        self.callback_transfer_drops.get(&(transfer, expression)) == Some(fact)
    }
}

impl Checker<'_, '_> {
    /// Both concrete routes are sealed at the exact point; there is no
    /// ordinary dispatch key or Borrow view for the conditional owner.
    pub(super) fn pending_owned_prefix(
        &mut self,
        expression: ExpressionId,
        args: &[ExpressionId],
    ) -> bool {
        use lang_frontend::ownership_checking::{
            ClosureCaptureEffect, ClosureCaptureMode, UnitDropPoint, UnitDropTarget,
        };

        let call = self.id(expression);
        let Some(receipt) = self.inputs.owned.pending_owned_callable_at(call) else {
            return false;
        };
        let (actual, split, first, scalar, exit) = receipt.points();
        let flat = *receipt.early_drop();
        let arms = receipt.arms();
        let Some(routes) = self
            .inputs
            .source_plan
            .pending_owned_arms(self.inputs.source_token, call)
        else {
            return false;
        };
        if actual != call
            || args != [first.expression(), scalar.expression()]
            || [split, first, scalar, exit]
                .iter()
                .any(|point| point.source_unit() != self.inputs.source_unit)
            || flat.point() != UnitDropPoint::ControlTransfer(exit)
            || flat.target() != UnitDropTarget::Temporary(first)
            || self.inputs.exact_drop_ordinal(&flat).is_none()
            || self
                .inputs
                .source_plan
                .call_site(self.inputs.source_token, call)
                .is_some()
            || routes[0].key() == routes[1].key()
        {
            return false;
        }
        let target =
            lang_frontend::type_checking::UnitCallableTarget::Declaration(receipt.target());
        for ((formation, selected), route) in arms.into_iter().zip(routes) {
            if formation.source_unit() != self.inputs.source_unit
                || route.formation() != formation
                || route.key().target() != target
                || !self.inputs.source_plan.is_pending_owned_instance(route.key())
                || !self.inputs.function_ids.contains_key(route.key())
                || !self.lambda_formation(formation.expression())
                || !self.inputs.callables.get(&formation).is_some_and(|plan|
                    matches!(plan.captures.as_slice(), [capture]
                        if capture.symbol == selected && capture.mode == ClosureCaptureMode::Owned
                            && capture.effect == ClosureCaptureEffect::Move && capture.captured_view.is_none()))
            {
                return false;
            }
        }
        let Ok(split) = self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(split.expression())
        else {
            return false;
        };
        let Expression::If { condition, .. } = split.payload() else {
            return false;
        };
        let accepted = self.expression(*condition) && self.expression(scalar.expression());
        if accepted {
            self.callback_transfer_drops.insert((exit, first), flat);
            self.migrated = true;
        }
        accepted
    }
}
