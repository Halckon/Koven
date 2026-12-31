//! Group-transparent projection lookup for the existing direct String print only.
use super::*;

impl DropPlanner<'_, '_> {
    pub(super) fn imported_string_field_print_projection(
        &self,
        loan: &UnitLoanFact,
        string: crate::type_checking::UnitTypeId,
    ) -> Option<crate::type_checking::UnitAggregateProjectionDescriptor> {
        let typed = self.checker.typed;
        let ast = self.checker.parsed.ast();
        let argument = loan.argument();
        if !matches!(
            ast.expressions().get(argument.expression()).ok()?.payload(),
            Expression::Group { .. }
        ) {
            return typed.aggregate_projection(argument);
        }
        // Preserve the actual pending outer argument token. Only a direct
        // expression-body print may use its grouped leaf as projection identity.
        if self.returned_value != Some(loan.call().expression())
            || self.function_block_item.is_some()
        {
            return None;
        }
        let mut chain = std::collections::BTreeSet::new();
        let mut leaf = argument;
        let receiver = loop {
            if !chain.insert(leaf)
                || typed.expression_type(leaf) != Some(string)
                || typed.expression_category(leaf) != Some(ExpressionCategory::Place)
                || typed.expression_falls_through(leaf) != Some(true)
            {
                return None;
            }
            match ast.expressions().get(leaf.expression()).ok()?.payload() {
                Expression::Group { expression } => {
                    leaf = self.checker.unit_expression(*expression)
                }
                Expression::Member {
                    receiver,
                    safe: false,
                    ..
                } => break self.checker.unit_expression(*receiver),
                _ => return None,
            }
        };
        // Scan each table once for the chain; reject duplicate or wrapper rows.
        let mut rows = typed
            .aggregate_projections()
            .iter()
            .filter(|row| chain.contains(&row.expression()));
        let row = *rows.next()?;
        (rows.next().is_none()
            && row.expression() == leaf
            && row.receiver()
                == crate::type_checking::UnitAggregateProjectionReceiver::Expression(receiver)
            && !typed
                .non_null_uses()
                .iter()
                .any(|row| chain.contains(&row.expression()) || row.expression() == receiver))
        .then_some(row)
    }
}
