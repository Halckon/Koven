//! Associate actual caller temporary/loan retirement with two guarded literal formations.
use super::super::callback_prefix::Witness;
use super::{
    DropPlanner, ExpressionId, PlannerDropFact, PlannerDropPoint, PlannerDropTarget, ValueState,
    pending_call::PendingTemporary,
};
use crate::{
    ownership_checking::{
        OwnershipCheckingError, UnitClosureCaptureSource, UnitDropFact,
        UnitIterationCleanupAction as Action, UnitLoanFact,
    },
    type_checking::UnitExpressionId,
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Scope {
    map_ends: BTreeMap<UnitExpressionId, Option<UnitLoanFact>>,
    map_retirements: BTreeMap<UnitExpressionId, Option<UnitDropFact>>,
    current: Option<Box<Current>>,
    pub(super) complete: BTreeMap<UnitExpressionId, Option<Receipt>>,
}

struct Current {
    witness: Witness,
    active: Option<usize>,
    arms: [Option<PendingArm>; 2],
    invalid: bool,
    normal_end: bool,
    early_end: bool,
    early: Option<Terminal>,
}

struct PendingArm {
    environment: PendingTemporary,
    rows: Option<[UnitDropFact; 2]>,
    origins: [crate::source::Span; 2],
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Receipt {
    pub(in crate::ownership_checking::compilation_unit) witness: Witness,
    pub(in crate::ownership_checking::compilation_unit) branch_exits: [[UnitDropFact; 2]; 2],
    pub(in crate::ownership_checking::compilation_unit) normal: Terminal,
    pub(in crate::ownership_checking::compilation_unit) early: Option<Terminal>,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Terminal {
    pub(in crate::ownership_checking::compilation_unit) flat_temporary: UnitDropFact,
    pub(in crate::ownership_checking::compilation_unit) arms: [[Action; 4]; 2],
}

impl DropPlanner<'_, '_> {
    pub(super) fn sealed_map_choices(
        &self,
        drops: &[UnitDropFact],
    ) -> Vec<crate::ownership_checking::UnitMapCallbackChoice> {
        use crate::ownership_checking::{
            UnitDropPoint as Point, UnitDropTarget, UnitMapCallbackChoice,
        };
        if self.callback_cleanup.map_retirements.is_empty() {
            return Vec::new();
        }
        let mut branches = std::collections::BTreeSet::new();
        let mut returns = BTreeMap::new();
        for row in drops {
            match row.point() {
                Point::BranchEntry { control, .. } | Point::BranchExit { control, .. } => {
                    branches.insert(control);
                }
                Point::CallReturn(call) => {
                    returns.entry(call).or_insert_with(Vec::new).push(row);
                }
                _ => {}
            }
        }
        self.callback_cleanup
            .map_retirements
            .iter()
            .filter_map(|(&call, row)| {
                let flat = (*row)?;
                let pair = self.checker.callback_prefix.map.get(&call)?.as_ref()?;
                let rows = returns.get(&call)?;
                if self.checker.call_dispatch.get(&call) != Some(&true)
                    || branches.contains(&pair.split)
                    || self.callback_cleanup.map_ends.get(&call)?.as_ref() != Some(&pair.loan)
                    || rows.first().copied() != Some(&flat)
                    || flat.is_conditional_temporary()
                    || rows.iter().skip(1).any(|row| row.target() == flat.target())
                    || rows.iter().any(|row| {
                        pair.arms.iter().any(|arm| {
                            row.target() == UnitDropTarget::Named(arm.source)
                                || row.target() == UnitDropTarget::Temporary(arm.formation)
                        })
                    })
                {
                    return None;
                }
                Some(UnitMapCallbackChoice {
                    split: pair.split,
                    arms: pair.arms.each_ref().map(|arm| (arm.formation, arm.source)),
                    loan: pair.loan.clone(),
                    flat,
                })
            })
            .collect()
    }
}

impl DropPlanner<'_, '_> {
    pub(super) fn begin_callback_cleanup(&mut self, call: ExpressionId) {
        let call = self.checker.unit_expression(call);
        if !self.loop_boundaries.is_empty() {
            return;
        }
        let Some(Some(witness)) = self.checker.callback_prefix.complete.get(&call) else {
            return;
        };
        let duplicate = self.callback_cleanup.complete.insert(call, None).is_some();
        if let Some(current) = self.callback_cleanup.current.as_mut() {
            current.invalid = true;
        } else if !duplicate {
            self.callback_cleanup.current = Some(Box::new(Current {
                witness: witness.clone(),
                active: None,
                arms: [None, None],
                invalid: false,
                normal_end: false,
                early_end: false,
                early: None,
            }));
        }
    }

    pub(super) fn start_callback_cleanup_arm(
        &mut self,
        split: ExpressionId,
        index: usize,
    ) -> Option<usize> {
        let id = self.checker.unit_expression(split);
        let current = self
            .callback_cleanup
            .current
            .as_mut()
            .filter(|item| item.witness.split == id)?;
        if current.active.replace(index).is_some() {
            current.invalid = true;
            return None;
        }
        Some(self.facts.len())
    }

    pub(super) fn observe_callback_formation(
        &mut self,
        expression: ExpressionId,
        state: &ValueState,
    ) -> Result<(), OwnershipCheckingError> {
        let Some(current) = self.callback_cleanup.current.as_deref() else {
            return Ok(());
        };
        let Some(index) = current.active else {
            return Ok(());
        };
        let formation = current.witness.arms[index].formation;
        if self.checker.unit_expression(expression) != formation {
            return Ok(());
        }
        let (left, right) = (
            current.witness.arms[0].source,
            current.witness.arms[1].source,
        );
        let (Some(a), Some(b)) = (state.position(left), state.position(right)) else {
            return Ok(());
        };
        let origins = [state.values[a].origin, state.values[b].origin];
        let origin = self
            .checker
            .parsed
            .ast()
            .expressions()
            .get(expression)?
            .span();
        let environment = self.make_pending_temporary(
            current.witness.call.expression(),
            expression,
            origin,
            false,
            state,
        )?;
        let current = self
            .callback_cleanup
            .current
            .as_mut()
            .expect("open callback");
        current.invalid |= current.arms[index]
            .replace(PendingArm {
                environment,
                rows: None,
                origins,
            })
            .is_some();
        Ok(())
    }

    pub(super) fn finish_callback_cleanup_arm(
        &mut self,
        split: ExpressionId,
        index: usize,
        base: Option<usize>,
    ) {
        let Some(base) = base else { return };
        let Some(current) = self.callback_cleanup.current.as_mut() else {
            return;
        };
        if current.active.take() != Some(index) {
            current.invalid = true;
            return;
        }
        let Some(arm) = current.arms[index].as_mut() else {
            current.invalid = true;
            return;
        };
        let point = PlannerDropPoint::BranchExit {
            control: split,
            branch: index,
        };
        let mut rows = self.facts[base..]
            .iter()
            .filter(|row| row.point() == point)
            .map(|row| row.into_unit(self.checker.source_unit));
        let (Some(a), Some(b), None) = (rows.next(), rows.next(), rows.next()) else {
            return;
        };
        let sources = current.witness.arms.each_ref().map(|arm| arm.source);
        let expected = |index| {
            (
                crate::ownership_checking::UnitDropTarget::Named(sources[index]),
                arm.origins[index],
            )
        };
        let actual = |row: UnitDropFact| (row.target(), row.value_origin());
        if [actual(a), actual(b)] == [expected(0), expected(1)]
            || [actual(a), actual(b)] == [expected(1), expected(0)]
        {
            arm.rows = Some([a, b]);
        }
    }

    // Both call-return and transfer observers run inside the existing extraction
    // of the actual pending loan; an emitted descriptor alone cannot end it.
    pub(super) fn observe_callback_end(&mut self, point: PlannerDropPoint, loan: &UnitLoanFact) {
        if let Some(Some(pair)) = self.checker.callback_prefix.map.get(&loan.call())
            && pair.first == loan.argument()
        {
            let valid =
                point == PlannerDropPoint::CallReturn(pair.call.expression()) && &pair.loan == loan;
            self.callback_cleanup
                .map_ends
                .entry(pair.call)
                .and_modify(|prior| *prior = None)
                .or_insert_with(|| valid.then(|| loan.clone()));
        }
        let Some(current) = self
            .callback_cleanup
            .current
            .as_mut()
            .filter(|item| &item.witness.loan == loan)
        else {
            return;
        };
        let slot = if point == PlannerDropPoint::CallReturn(current.witness.call.expression()) {
            &mut current.normal_end
        } else if current
            .witness
            .exit
            .is_some_and(|exit| point == PlannerDropPoint::ControlTransfer(exit.expression()))
        {
            &mut current.early_end
        } else {
            current.invalid = true;
            return;
        };
        current.invalid |= std::mem::replace(slot, true);
    }

    pub(super) fn observe_callback_temporary(
        &mut self,
        point: PlannerDropPoint,
        pending: &PendingTemporary,
        before: usize,
    ) {
        let call = self.checker.unit_expression(pending.control);
        if let Some(Some(pair)) = self.checker.callback_prefix.map.get(&call)
            && pending.holds_borrowed_temporary(pending.control, pair.first.expression())
            && pending.is_single_while_body()
        {
            let row = match &self.facts[before..] {
                [row]
                    if point == PlannerDropPoint::CallReturn(pending.control)
                        && row.point() == point
                        && row.target()
                            == PlannerDropTarget::Temporary(pair.first.expression())
                        && self
                            .callback_cleanup
                            .map_ends
                            .get(&call)
                            .and_then(Option::as_ref)
                            == Some(&pair.loan) =>
                {
                    Some(row.into_unit(self.checker.source_unit))
                }
                _ => None,
            };
            self.callback_cleanup
                .map_retirements
                .entry(call)
                .and_modify(|prior| *prior = None)
                .or_insert(row);
        }
        let Some(current) = self.callback_cleanup.current.as_mut() else {
            return;
        };
        let call = current.witness.call.expression();
        if !pending.holds_borrowed_temporary(call, current.witness.first.expression()) {
            return;
        }
        let [row] = &self.facts[before..] else {
            current.invalid = true;
            return;
        };
        if row.point() != point
            || row.target() != PlannerDropTarget::Temporary(current.witness.first.expression())
        {
            current.invalid = true;
            return;
        }
        let normal = point == PlannerDropPoint::CallReturn(call) && current.normal_end;
        let early = current.early_end
            && current
                .witness
                .exit
                .is_some_and(|exit| point == PlannerDropPoint::ControlTransfer(exit.expression()));
        if current.invalid || current.active.is_some() || (!normal && !early) {
            return;
        }
        let [Some(left), Some(right)] = &current.arms else {
            return;
        };
        let build = |index: usize, plan: &PendingArm| {
            let id = &current.witness.arms[index];
            let environment =
                plan.environment
                    .scoped_callback_drop(call, id.formation.expression(), point)?;
            let backing = PlannerDropFact::new(
                point,
                PlannerDropTarget::Named(id.source),
                plan.origins[index],
            );
            let ActiveLoanOwner::Closure(formation) = id.capture.owner else {
                return None;
            };
            if id.formation != formation {
                return None;
            }
            Some([
                Action::EndCallLoan(current.witness.loan.clone()),
                super::owner_transport::capture::shared_capture_end_action(
                    formation,
                    UnitClosureCaptureSource::Symbol(id.source),
                ),
                Action::Drop(environment.into_unit(self.checker.source_unit)),
                Action::Drop(backing.into_unit(self.checker.source_unit)),
            ])
        };
        let (Some(left_actions), Some(right_actions), Some(left_rows), Some(right_rows)) =
            (build(0, left), build(1, right), left.rows, right.rows)
        else {
            return;
        };
        let terminal = Terminal {
            flat_temporary: row.into_unit(self.checker.source_unit),
            arms: [left_actions, right_actions],
        };
        if early {
            current.invalid |= current.early.replace(terminal).is_some();
        } else {
            if current.witness.exit.is_some() != current.early.is_some() {
                return;
            }
            let Some(current) = self.callback_cleanup.current.take() else {
                return;
            };
            let receipt = Receipt {
                witness: current.witness,
                branch_exits: [left_rows, right_rows],
                normal: terminal,
                early: current.early,
            };
            self.callback_cleanup
                .complete
                .insert(receipt.witness.call, Some(receipt));
        }
    }
}

use super::super::ActiveLoanOwner;
