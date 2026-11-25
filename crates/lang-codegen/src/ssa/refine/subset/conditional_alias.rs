use super::super::conditional_alias::conditional_alias_split;
use super::*;
use lang_frontend::type_checking::UnitStatementId;

impl Checker<'_, '_> {
    pub(super) fn conditional_alias_scope(
        &mut self,
        scope: UnitStatementId,
        elements: &[StatementId],
    ) -> bool {
        let Some(receipt) = self.inputs.owned.conditional_alias_cleanup(scope) else {
            return false;
        };
        if receipt.scope() != scope
            || !elements
                .iter()
                .copied()
                .eq(receipt.statements().map(UnitStatementId::statement))
        {
            return false;
        }
        let (split, call) = receipt.points();
        let arms = receipt.arms();
        let argument = receipt.view_end().map(|view| view.argument().expression());
        let values = argument.as_slice();
        if split.source_unit() != self.inputs.source_unit
            || call.source_unit() != self.inputs.source_unit
            || !self.call(call.expression(), values)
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
        let Some((condition, _)) = conditional_alias_split(receipt, node.payload()) else {
            return false;
        };
        let ok = self.expression(condition)
            && arms.into_iter().all(|(formation, source)| {
                formation.source_unit() == self.inputs.source_unit
                    && self.known.contains(&source)
                    && self.callable_value_expr(formation.expression())
            });
        self.migrated |= ok;
        ok
    }
}
