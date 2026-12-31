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

    pub(in crate::ssa::refine::subset) fn callable_entry_drop(
        &self,
        control: UnitExpressionId,
        branch: usize,
        target: lang_frontend::ownership_checking::UnitDropTarget,
    ) -> bool {
        use lang_frontend::ownership_checking::UnitDropTarget;
        if control.source_unit() != self.inputs.source_unit {
            return false;
        }
        let UnitDropTarget::Named(symbol) = target else {
            return false;
        };
        let captured = self.shared_capture_bindings.contains_key(&symbol);
        match self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(control.expression())
            .map(|node| node.payload())
        {
            Ok(Expression::If { .. }) if branch < 2 => {
                captured
                    || self
                        .named_callable_backings
                        .get(&control)
                        .is_some_and(|backings| backings[1 - branch] == symbol)
            }
            // `when` 的分支入口与 `if` 相同：闭包在这条路径上不再使用，先释放它的捕获借用。
            Ok(Expression::When { .. }) => captured,
            _ => false,
        }
    }
}
