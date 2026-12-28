//! Projection of the ordered actual direct call cleanup actions.
use super::{
    Action, DropPlanner, LoanKind, OwnedResultTemporaryKind, PlannerDropPoint,
    TemporaryArgumentUnwinds, UnitDirectCallLoanEndFact, UnitDropTarget,
};
use std::collections::BTreeMap;

impl DropPlanner<'_, '_> {
    pub(super) fn collect_direct_call_ends(
        &self,
        include_supplemental_unwinds: bool,
    ) -> (Vec<UnitDirectCallLoanEndFact>, TemporaryArgumentUnwinds) {
        // 本 planner 只处理一个 source 的 AST；稳定下标与 point 种类组成唯一计数 key。
        let mut preceding_drops: BTreeMap<(bool, usize), usize> = BTreeMap::new();
        let mut preceding_call_loan_ends = BTreeMap::<_, usize>::new();
        let mut ends = Vec::new();
        let mut temporary_unwinds = TemporaryArgumentUnwinds::default();
        let concat_prefix = self.concat_prefix_cleanup_ordinals();
        let signed_driver = self.signed_driver_cleanup_ordinals();
        let mut actions = self
            .iteration_actions
            .iter_direct_call_ends()
            .enumerate()
            .peekable();
        while let Some((ordinal, ((point, action), projected_print))) = actions.next() {
            let key = match point {
                PlannerDropPoint::CallReturn(call) => (false, call.index()),
                PlannerDropPoint::ControlTransfer(transfer) => (true, transfer.index()),
                _ => continue,
            };
            let count = preceding_drops.entry(key).or_insert(0);
            match action {
                Action::Drop(_) => *count += 1,
                Action::EndCallLoan(loan) => {
                    let loan_count = preceding_call_loan_ends.entry(key).or_default();
                    // A grouped String constant borrows the inner materialization.
                    // Observe its actual loan end when a later argument propagates.
                    let propagated_constant = matches!(point, PlannerDropPoint::ControlTransfer(exit)
                        if self.checker.typed.result_propagation(self.checker.unit_expression(*exit)).is_some())
                        && self
                            .direct_call_for_loan(loan, LoanKind::Shared)
                            .is_some_and(|call| call.receiver().is_none())
                        && self
                            .checker
                            .constant_temporary_origin(loan.argument().expression())
                            .is_some()
                        && self.completed_string_argument(loan);
                    let scalar_string = !key.0
                        && self.observes_owned_result_argument_return(loan)
                            == Some(OwnedResultTemporaryKind::ScalarString);
                    // This new bounded receipt is emitted only for the exact
                    // actual end followed by its existing unconditional drop.
                    // A single lookahead preserves the linear cleanup traversal.
                    let exact_result_drop = !scalar_string
                        || (*count == 0
                            && *loan_count == 0
                            && matches!(
                                actions.peek(),
                                Some((_, ((next_point, Action::Drop(drop)), _)))
                                    if next_point == point
                                        && drop.point() == point.into_unit(self.checker.source_unit)
                                        && drop.target() == UnitDropTarget::Temporary(loan.argument())
                                        && drop.value_origin() == loan.begin_span()
                                        && !drop.is_conditional_temporary()
                            ));
                    let destination = if exact_result_drop
                        && (self.observes_call_loan(loan, LoanKind::Shared, key.0)
                            || propagated_constant
                            || concat_prefix.contains(&ordinal)
                            || signed_driver.contains(&ordinal)
                            || (!key.0
                                && projected_print
                                && loan.call().source_unit() == self.checker.source_unit))
                    {
                        Some(&mut ends)
                    } else if include_supplemental_unwinds && key.0 {
                        if self.singleton_temporary_argument(loan) {
                            Some(&mut temporary_unwinds.singleton_temporaries)
                        } else if self.class_result_argument(loan) {
                            Some(&mut temporary_unwinds.class_results)
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    #[cfg(test)]
                    super::imported_selector_observation::record(
                        self.checker.parsed.source_id(),
                        loan,
                        point.into_unit(self.checker.source_unit),
                        ordinal,
                        *count,
                        *loan_count,
                        destination.is_some(),
                    );
                    if let Some(destination) = destination {
                        destination.push(UnitDirectCallLoanEndFact {
                            loan: loan.clone(),
                            point: point.into_unit(self.checker.source_unit),
                            preceding_drops: *count,
                            preceding_call_loan_ends: *loan_count,
                        });
                    }
                    *loan_count += 1;
                }
                _ => {}
            }
        }
        (ends, temporary_unwinds)
    }
}
