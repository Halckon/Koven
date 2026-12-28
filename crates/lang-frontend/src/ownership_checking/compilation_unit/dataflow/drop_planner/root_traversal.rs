//! Original source-root and visited-lambda traversal; opt-in observation does not change execution.
use super::*;

impl DropPlanner<'_, '_> {
    pub(super) fn run(mut self) -> Result<Self, OwnershipCheckingError> {
        self.run_in_place()?;
        Ok(self)
    }

    pub(super) fn run_in_place(&mut self) -> Result<(), OwnershipCheckingError> {
        for &root in self.checker.parsed.roots() {
            if self.route_nested_callable_root(root)? {
                continue;
            }
            if self.route_conditional_break_root(root)? {
                continue;
            }
            #[cfg(test)]
            let trace_start = self.origin_probe.as_ref().map(Vec::len);
            self.alternative_site = alternative_terminal_lane::exact_site(self.checker, root);
            let item = crate::type_checking::UnitItemId::new(self.checker.source_unit, root);
            self.active_same_backing_scope = self.checker.same_backing_ranges.get(&item);
            self.retained_map_begin_root(root);
            let planned = self.item(root);
            self.retained_map_finish_root(root, planned.is_ok());
            self.active_same_backing_scope = None;
            planned?;
            self.alternative_site = None;
            #[cfg(test)]
            if let (Some(ranges), Some(start), Some(events)) =
                (&mut self.root_trace_ranges, trace_start, &self.origin_probe)
            {
                ranges.push((
                    crate::type_checking::UnitItemId::new(self.checker.source_unit, root),
                    start..events.len(),
                ));
            }
        }
        for (lambda, node) in self.checker.parsed.ast().expressions().iter() {
            if self.isolated_nested_callable_lambda(self.checker.unit_expression(lambda)) {
                continue;
            }
            let Expression::Lambda {
                opener_span,
                parameters,
                arrow_span,
                body,
                ..
            } = node.payload()
            else {
                continue;
            };
            if !self
                .checker
                .visited_lambdas
                .contains(&self.checker.unit_expression(lambda))
            {
                continue;
            }
            let mut effective_parameters = parameters.clone();
            if arrow_span.is_none()
                && let Some(symbol) = self.checker.symbols_by_span.get(&span_key(*opener_span))
                && self.checker.typed.body_parameter_mode(*symbol).is_some()
            {
                effective_parameters.push(*opener_span);
            }
            self.plan_lambda_body(lambda, &effective_parameters, *body)?;
        }
        Ok(())
    }
}
