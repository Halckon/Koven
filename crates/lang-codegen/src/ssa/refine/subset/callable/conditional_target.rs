//! Admission for call targets selected by a conditional and their original drops.
use super::*;

impl Checker<'_, '_> {
    pub(super) fn conditional_callable_target(
        &mut self,
        id: UnitExpressionId,
        callee: ExpressionId,
        condition: ExpressionId,
        values: &[ExpressionId],
    ) -> bool {
        if let Some(receipt) = self.inputs.owned.named_callable_cleanup(id) {
            let (call, split, argument, _) = receipt.points();
            let identities = receipt.arms().each_ref().map(|arm| arm.identities());
            let admitted = call == id
                && split == self.id(callee)
                && values == [argument.expression()]
                && self.expression(condition)
                && identities.into_iter().all(|(binding, formation, _)| {
                    formation.source_unit() == self.inputs.source_unit
                        && self.known.contains(&binding)
                        && self.callables.contains(&binding)
                        && self.inputs.callables.contains_key(&formation)
                });
            if admitted {
                self.named_callable_backings
                    .insert(split, identities.map(|(_, _, backing)| backing));
            }
            admitted
        } else {
            self.inputs
                .owned
                .computed_callee_cleanup(id)
                .cloned()
                .is_some_and(|receipt| {
                    receipt.points() == (id, self.id(callee))
                        && values.is_empty()
                        && self.expression(condition)
                        && receipt.arms().iter().all(|arm| {
                            let (formation, _) = arm.identities();
                            formation.source_unit() == self.inputs.source_unit
                                && self.callable_value_expr(formation.expression())
                        })
                })
        }
    }

    pub(in crate::ssa::refine::subset) fn shared_if_entry_drop(
        &self,
        control: UnitExpressionId,
        branch: usize,
        target: lang_frontend::ownership_checking::UnitDropTarget,
    ) -> bool {
        use lang_frontend::ownership_checking::UnitDropTarget;
        control.source_unit() == self.inputs.source_unit
            && branch < 2
            && self
                .inputs
                .parsed
                .ast()
                .expressions()
                .get(control.expression())
                .is_ok_and(|node| matches!(node.payload(), Expression::If { .. }))
            && matches!(target, UnitDropTarget::Named(symbol)
                if self.shared_capture_bindings.contains_key(&symbol)
                    || self.named_callable_backings.get(&control)
                        .is_some_and(|backings| backings[1 - branch] == symbol))
    }
}
