//! Admission of proven direct and inline Range carrier returns.
use super::*;

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn carrier_return_body(
        &mut self,
        control_expr: ExpressionId,
        value_expr: ExpressionId,
    ) -> bool {
        if self.inputs.carrier_return.is_none() {
            return false;
        }
        let return_id = self.id(control_expr);
        let value_id = self.id(value_expr);
        if !self
            .inputs
            .owned
            .borrow_results()
            .range_return_origins()
            .iter()
            .any(|f| f.expression() == return_id || f.expression() == value_id)
        {
            return false;
        }
        let actual = self.ungrouped(value_expr);
        let id = self.id(actual);
        let ok = if let Some(receipt) = self.inputs.inline_carrier_return(id) {
            self.inline_carrier_return_body(actual, receipt)
        } else {
            self.range_call(value_expr)
        };
        self.migrated |= ok;
        ok
    }

    fn inline_carrier_return_body(
        &mut self,
        actual: ExpressionId,
        receipt: super::super::super::inline_range::InlineCarrierReturn,
    ) -> bool {
        let id = self.id(actual);
        let Ok(node) = self.inputs.parsed.ast().expressions().get(actual) else {
            return false;
        };
        let Expression::Call { arguments, .. } = node.payload() else {
            return false;
        };
        let [source, count] = arguments.as_slice() else {
            return false;
        };
        self.expression_type(actual)
            .is_some_and(|ty| self.range_view_element(ty).is_some())
            && self
                .inputs
                .source_plan
                .call_site(self.inputs.source_token, id)
                .is_some_and(|site| self.inputs.function_ids.contains_key(site.key()))
            && receipt.upstream.call() == self.id(source.value)
            && self.result_call(source.value, receipt.upstream)
            && self.expression(count.value)
    }
}
