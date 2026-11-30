//! The Range is already live before the conditional second Borrow operand.
use super::super::*;
use super::*;
use crate::ownership_checking::UnitDropPoint;

impl Checker<'_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn qualified_conditional_range_first(
        &self,
        outer: ExpressionId,
        carrier: ExpressionId,
    ) -> bool {
        let outer = self.unit_expression(outer);
        self.conditional_scope
            .as_ref()
            .and_then(|book| book.rows.get(&outer))
            .is_some_and(|row| {
                row.site.range_first
                    && row.site.carrier == self.unit_expression(carrier)
                    && row.phase == Phase::Pending
            })
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn range_first_list_arm(
        &self,
        control: ExpressionId,
        arm: usize,
        body: StatementId,
        state: &State,
    ) -> Option<(ExpressionId, ExpressionId)> {
        use super::super::super::flow::ActiveLoanTarget;
        let control = self.unit_expression(control);
        let book = self.conditional_scope.as_ref()?;
        let row = book.rows.get(book.locators.get(&control)?)?;
        let Phase::RangePrefix(prefix) = &row.phase else {
            return None;
        };
        let UnitLoanTarget::Place(left) = &row.site.origins[0] else {
            return None;
        };
        let UnitLoanTarget::Place(right) = &row.site.origins[1] else {
            return None;
        };
        let range = self.range_use(row.site.carrier.expression())?;
        if arm != 1
            || row.site.control != control
            || row.site.arm != Some(body)
            || range.site() != RangeUseSite::Call(row.site.outer)
            || range.origin() != &row.site.origins[0]
            || (range.source_loan().call(), range.source_loan().argument())
                != (row.site.carrier, row.site.upstream[0])
            || range
                .upstream_source_loan()
                .is_none_or(|r| [r.call(), r.argument()] != row.site.upstream)
            || [left, right]
                .iter()
                .any(|p| state.moved.contains_key(&p.root()))
            || state
                .loans
                .iter()
                .any(|loan| loan.target == ActiveLoanTarget::Place(right.clone()))
            || prefix.iter().any(|fact| {
                state
                    .loans
                    .iter()
                    .filter(|loan| {
                        loan.owner == ActiveLoanOwner::Call(row.site.outer)
                            && loan.origin == fact.begin_span()
                            && loan.kind == LoanKind::Shared
                            && !loan.reserved
                            && loan.target == ActiveLoanTarget::Place(left.clone())
                    })
                    .count()
                    != 1
            })
        {
            return None;
        }
        Some((row.site.outer.expression(), row.site.list[0].expression()))
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn qualified_range_first_list_delivery(
        &self,
        outer: ExpressionId,
        wrapper: ExpressionId,
        actual: ExpressionId,
    ) -> bool {
        let outer = self.unit_expression(outer);
        self.conditional_scope
            .as_ref()
            .and_then(|book| book.rows.get(&outer))
            .is_some_and(|row| {
                matches!(row.phase, Phase::RangePrefix(_))
                    && row.site.control == self.unit_expression(wrapper)
                    && row.site.list[0] == self.unit_expression(actual)
            })
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn check_range_first_list_arm(
        &mut self,
        outer: ExpressionId,
        control: ExpressionId,
        right: ExpressionId,
        body: StatementId,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let q = self.unit_expression(outer);
        let row = &self.conditional_scope.as_ref().unwrap().rows[&q];
        let site = row.site.clone();
        let start = self.loans.len();
        let diagnostics = self.diagnostics.len();
        let previous = self.allowed_borrow_call.replace(right);
        let flows = self.check_control_body(
            body,
            state,
            ExpressionUse::Place {
                parameter_span: None,
            },
            false,
        );
        self.allowed_borrow_call = previous;
        let mut flows = flows?;
        let [call, argument] = site.list;
        let source = Tracker::exact_shared(&self.loans[start..], call, argument, &site.origins[1]);
        if self.diagnostics.len() != diagnostics || flows.next.is_none() || source.is_none() {
            self.conditional_scope.as_mut().unwrap().poison(q);
            return Ok(flows);
        }
        let uses = self.borrow_results.call_uses.len();
        self.record_borrow_call_use(outer, control, right, false, start, &mut flows)?;
        if !matches!(&self.borrow_results.call_uses[uses..], [row]
            if row.expression() == call && row.source_loan().argument() == argument
                && row.origin() == &site.origins[1] && row.end_point() == UnitDropPoint::CallReturn(q))
        {
            self.conditional_scope.as_mut().unwrap().poison(q);
        }
        Ok(flows)
    }
}
