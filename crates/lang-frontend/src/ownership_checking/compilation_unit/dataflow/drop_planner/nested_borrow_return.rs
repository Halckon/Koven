//! Take the real two-loan state only at the selected wrapper's own return.
use super::*;
use crate::ownership_checking::{UnitIterationCleanupAction as Action, UnitLoanFact};

impl DropPlanner<'_, '_> {
    pub(super) fn nested_return_loan_to_keep(
        &self,
        call: UnitExpressionId,
        state: &ValueState,
    ) -> Option<UnitLoanFact> {
        let [upstream, child] = self.checker.nested_borrow_returns.pair(call)?;
        let expected = if upstream.call() == call {
            upstream
        } else {
            child
        };
        let mut same = 0;
        let mut parent = 0;
        for pending in &state.pending_loans {
            if let model::PendingLoan(Action::EndCallLoan(loan), _, Some(_)) = pending {
                same += usize::from(loan == expected);
                parent += usize::from(loan == upstream);
            }
        }
        (same == 1 && parent == 1).then(|| expected.clone())
    }

    pub(super) fn seal_nested_return(
        &mut self,
        returned: UnitExpressionId,
        point: ExpressionId,
        state: &mut ValueState,
    ) {
        if self.checker.unit_expression(point) != returned
            || !state.borrow_forward_transports.is_empty()
            || !state.borrow_call_transports.is_empty()
        {
            return;
        }
        let Some([expected_upstream, expected_child]) =
            self.checker.nested_borrow_returns.pair(returned)
        else {
            return;
        };
        if expected_child.call() != returned {
            return;
        }
        let [
            model::PendingLoan(Action::EndCallLoan(upstream), upstream_depth, Some(upstream_begin)),
            model::PendingLoan(Action::EndCallLoan(child), child_depth, Some(child_begin)),
        ] = state.pending_loans.as_slice()
        else {
            return;
        };
        if upstream != expected_upstream
            || child != expected_child
            || upstream_depth != child_depth
            || !upstream_begin.precedes(child_begin)
        {
            return;
        }
        // This is a transfer of the actual active chain, not two retirements at
        // CallReturn. The inherited root is neither newly acquired nor ended.
        state.pending_loans.clear();
        self.nested_return_seals
            .entry(returned)
            .and_modify(|state| *state = false)
            .or_insert(true);
    }
}
