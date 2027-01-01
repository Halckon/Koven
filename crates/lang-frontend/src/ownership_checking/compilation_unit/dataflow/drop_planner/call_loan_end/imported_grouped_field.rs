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
        // Preserve the actual pending outer argument token. An exact authored
        // function expression body is immutable authority at both pending
        // retirement and later collection of its real CallReturn action.
        // Planner returned_value/function_block_item have already been restored
        // by collection time; neither is proof of this exact authored site.
        if !self
            .checker
            .has_direct_imported_grouped_field_body(loan.call())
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
        // The same immutable Unit index serves every source and every grouped
        // candidate. A group row (even a duplicate), missing/duplicate leaf or
        // any non-null row on the chain/receiver still rejects exactly.
        let rows = self.checker.imported_grouped_field_rows();
        let row = rows.unique_projection(leaf)?;
        (row.expression() == leaf
            && row.receiver()
                == crate::type_checking::UnitAggregateProjectionReceiver::Expression(receiver)
            && !chain.iter().any(|&expression| {
                expression != leaf && rows.has_projection(expression)
                    || rows.has_non_null(expression)
            })
            && !rows.has_non_null(receiver))
        .then_some(row)
    }
}
