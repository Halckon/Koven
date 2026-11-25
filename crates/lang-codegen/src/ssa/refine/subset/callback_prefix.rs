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
