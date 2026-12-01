//! Validate the executed return-borrow retirement against the same operands.
use super::*;

impl DropPlanner<'_, '_> {
    /// Seal the exact, already performed exit independently of observation handles.
    /// Operands are validated against the normal retirement of the same transaction.
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn return_borrow_retirements(
        &self,
    ) -> Vec<crate::ownership_checking::compilation_unit::loan::ReturnBorrowRetirement> {
        let candidates = &self.checker.return_borrow_candidates;
        if candidates.is_empty() {
            return Vec::new();
        }
        let mut transactions = BTreeMap::new();
        for (ordinal, transaction) in self
            .iteration_actions
            .consumer_transports()
            .into_iter()
            .enumerate()
        {
            #[cfg(test)]
            visit(Lane::NormalRow);
            let [consumer, _] = transaction.ended_loans();
            let key = (consumer.call(), consumer.argument());
            if candidates.contains_key(&key) {
                transactions
                    .entry(key)
                    .and_modify(|previous| *previous = None)
                    .or_insert(Some((ordinal, transaction)));
            }
        }

        // One planner belongs to one source. Preserve the original action ordinal
        // while collecting only the terminal exits nominated by these candidates.
        let mut actions: BTreeMap<_, Vec<_>> = candidates
            .values()
            .map(|&(_, exit, _)| (exit.index(), Vec::new()))
            .collect();
        for (ordinal, (point, action)) in self.iteration_actions.iter().enumerate() {
            #[cfg(test)]
            visit(Lane::CleanupRow);
            if let PlannerDropPoint::ControlTransfer(exit) = point
                && let Some(records) = actions.get_mut(&exit.index())
            {
                records.push((ordinal, action));
            }
        }
        let mut sealed = Vec::new();
        for (&(call, operand), &(control, exit, tail)) in candidates {
            if let Some(pair) = self.checker.list_return_pair(call) {
                // Never publish a singleton from a jointly authorized call.
                if operand != pair.operands[0]
                    || control != pair.control
                    || exit != pair.exit
                    || tail.is_some()
                {
                    continue;
                }
                let Some(&(other_control, other_exit, other_tail)) =
                    candidates.get(&(call, pair.operands[1]))
                else {
                    continue;
                };
                if (other_control, other_exit, other_tail) != (control, exit, tail) {
                    continue;
                }
                let ((left_order, left), (right_order, right)) = match (
                    transactions.get(&(call, operand)).and_then(Option::as_ref),
                    transactions
                        .get(&(call, pair.operands[1]))
                        .and_then(Option::as_ref),
                ) {
                    (Some(left), Some(right)) if right.0 < left.0 => (left, right),
                    _ => continue,
                };
                let Some(actual) = actions.get(&exit.index()) else {
                    continue;
                };
                let (Some(mut first), Some(mut second)) = (
                    self.seal_return_borrow_retirement(control, exit, None, left, actual),
                    self.seal_return_borrow_retirement(control, exit, None, right, actual),
                ) else {
                    continue;
                };
                if !Self::check_joint_list_return(
                    &first,
                    &second,
                    [right, left],
                    actual,
                    pair.drop_roots,
                ) {
                    continue;
                }
                debug_assert!(right_order < left_order);
                first.peer = Some(second.ended_loans()[1].call());
                second.peer = Some(first.ended_loans()[1].call());
                sealed.extend([first, second]);
                continue;
            }
            let Some((_, transaction)) =
                transactions.get(&(call, operand)).and_then(Option::as_ref)
            else {
                continue;
            };
            let Some(actual) = actions.get(&exit.index()) else {
                continue;
            };
            if let Some(proof) =
                self.seal_return_borrow_retirement(control, exit, tail, transaction, actual)
            {
                sealed.push(proof);
            }
        }
        sealed
    }
}
