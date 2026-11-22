//! A later argument can abandon a formed callback on one verified iteration exit.
use super::Checker;
use lang_frontend::{
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitClosureCaptureSource,
        UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action, UnitLoanFact,
        UnitLoanTarget,
    },
    type_checking::UnitExpressionId,
};

impl Checker<'_, '_> {
    pub(super) fn callback_abandoned_at(
        &self,
        expression: UnitExpressionId,
        transfer: UnitExpressionId,
        loan: &UnitLoanFact,
    ) -> bool {
        if self.inputs.owned.call_may_dispatch(loan.call()) == Some(false) {
            return true;
        }
        if loan.kind() != LoanKind::Shared
            || loan.argument() != expression
            || loan.target() != &UnitLoanTarget::Temporary(expression)
            || expression.source_unit() != self.inputs.source_unit
            || transfer.source_unit() != self.inputs.source_unit
        {
            return false;
        }
        let lambda = self.id(self.ungrouped(expression.expression()));
        let Some(callable) = self.inputs.callables.get(&lambda) else {
            return false;
        };
        let [capture] = callable.captures.as_slice() else {
            return false;
        };
        if capture.mode != ClosureCaptureMode::Shared
            || capture.effect != ClosureCaptureEffect::Borrow
        {
            return false;
        }
        let point = UnitDropPoint::ControlTransfer(transfer);
        let Some(actions) = self.inputs.owned.iteration_cleanup_at(point) else {
            // Outside providers the direct-call witness carries the same
            // evaluated argument token and its position relative to real drops.
            let mut ends = self
                .inputs
                .owned
                .direct_call_loan_ends()
                .iter()
                .filter(|end| end.point() == point && end.loan() == loan);
            let Some(end) = ends.next() else {
                return false;
            };
            if ends.next().is_some() {
                return false;
            }
            let targets = self
                .inputs
                .owned
                .drops()
                .iter()
                .filter(|drop| drop.point() == point)
                .skip(end.preceding_drops())
                .map(|drop| drop.target())
                .collect::<Vec<_>>();
            return targets
                .windows(2)
                .filter(|targets| {
                    matches!(
                        targets, [environment, backing]
                            if *environment == UnitDropTarget::Temporary(expression)
                            && *backing == UnitDropTarget::Named(capture.symbol)
                    )
                })
                .count()
                == 1;
        };
        // The first loan is to the temporary callback passed to the callee.
        // The capture itself is ended by dropping that environment in SSA.
        actions
            .windows(4)
            .filter(|window| {
                matches!(
                    window,
                    [Action::EndCallLoan(actual), Action::EndCaptureLoan { closure, source },
                     Action::Drop(environment), Action::Drop(backing)]
                        if actual == loan
                        && *closure == lambda
                        && *source == UnitClosureCaptureSource::Symbol(capture.symbol)
                        && environment.target() == UnitDropTarget::Temporary(expression)
                        && environment.point() == point
                        && backing.target() == UnitDropTarget::Named(capture.symbol)
                        && backing.point() == point
                )
            })
            .count()
            == 1
    }
}
