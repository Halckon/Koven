//! Private selected-owner cleanup, separate from the existing flat fallback plan.
use super::super::{ActiveLoan, ActiveLoanOwner, ActiveLoanTarget, named_callable_prefix::Witness};
use super::{
    DropPlanner, ExpressionId, OwnedValue, PlannerDropPoint, PlannerDropTarget, ValueState,
    owner_cleanup::OwnerTeardown,
};
use crate::ownership_checking::{
    UnitClosureCaptureSource, UnitDropFact, UnitIterationCleanupAction,
};
use crate::type_checking::UnitExpressionId;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Scope {
    pending: Option<Box<Pending>>,
    pub(super) complete: BTreeMap<UnitExpressionId, Option<Receipt>>,
}

struct Pending {
    witness: Witness,
    arms: [Option<Selected>; 2],
    early: Option<[Option<[UnitIterationCleanupAction; 3]>; 2]>,
}

pub(super) struct Incoming {
    environment: OwnedValue,
    backing: OwnedValue,
    first_exit_row: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Receipt {
    pub(in crate::ownership_checking::compilation_unit) witness: Witness,
    pub(in crate::ownership_checking::compilation_unit) arms: [Arm; 2],
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Arm {
    pub(in crate::ownership_checking::compilation_unit) stale_backing: UnitDropFact,
    pub(in crate::ownership_checking::compilation_unit) at_return: [UnitIterationCleanupAction; 3],
    pub(in crate::ownership_checking::compilation_unit) at_transfer:
        Option<[UnitIterationCleanupAction; 3]>,
}

impl DropPlanner<'_, '_> {
    pub(super) fn begin_named_callable_cleanup(&mut self, call: ExpressionId) {
        let call = self.checker.unit_expression(call);
        let Some(Some(witness)) = self.checker.named_callable_prefixes.get(&call) else {
            return;
        };
        let duplicate = self
            .named_callable_cleanup
            .complete
            .insert(call, None)
            .is_some();
        let nested = self.named_callable_cleanup.pending.take().is_some();
        if !duplicate && !nested {
            self.named_callable_cleanup.pending = Some(Box::new(Pending {
                witness: witness.clone(),
                arms: [None, None],
                early: None,
            }));
        }
    }

    pub(super) fn named_callable_arm_input(
        &self,
        split: ExpressionId,
        index: usize,
        state: &ValueState,
    ) -> Option<Incoming> {
        let pending = self.named_callable_cleanup.pending.as_deref()?;
        let [left, right] = &pending.witness.arms;
        let (arm, skipped) = if index == 0 {
            (left, right)
        } else {
            (right, left)
        };
        if pending.witness.split != self.checker.unit_expression(split)
            || state.closures.get(&arm.binding) != Some(&arm.formation.expression())
            || state.position(skipped.binding).is_some()
            || state.position(skipped.source).is_some()
        {
            return None;
        }
        Some(Incoming {
            environment: state.values[state.position(arm.binding)?].clone(),
            backing: state.values[state.position(arm.source)?].clone(),
            first_exit_row: self.facts.len(),
        })
    }

    pub(super) fn finish_named_callable_arm(
        &mut self,
        split: ExpressionId,
        index: usize,
        tail: Option<ExpressionId>,
        state: &ValueState,
        incoming: Option<Incoming>,
    ) {
        let Some(Incoming {
            environment,
            backing,
            first_exit_row,
        }) = incoming
        else {
            return;
        };
        let Some(pending) = self.named_callable_cleanup.pending.as_deref_mut() else {
            return;
        };
        let arm = &pending.witness.arms[index];
        let ast = self.checker.parsed.ast();
        let tail_symbol = tail.and_then(|mut id| {
            loop {
                let node = ast.expressions().get(id).ok()?;
                match node.payload() {
                    crate::parser::Expression::Group { expression } => id = *expression,
                    crate::parser::Expression::Name => {
                        break self.checker.reference_symbol(node.span());
                    }
                    _ => break None,
                }
            }
        });
        // The evaluated tail took this exact named environment; the normal flat plan
        // removed its backing at BranchExit. Only that actual row may be relocated.
        let edge = PlannerDropPoint::BranchExit {
            control: split,
            branch: index,
        };
        if tail_symbol != Some(arm.binding)
            || state.closures.contains_key(&arm.binding)
            || state.position(arm.binding).is_some()
            || state.position(arm.source).is_some()
        {
            return;
        }
        let rows = &self.facts[first_exit_row..];
        let mut candidates = rows.iter().filter(|row| {
            row.target() == PlannerDropTarget::Named(arm.source) && row.point() == edge
        });
        let Some(stale) = candidates
            .next()
            .map(|row| row.into_unit(self.checker.source_unit))
        else {
            return;
        };
        if stale.value_origin() != backing.origin
            || candidates.next().is_some()
            || rows
                .iter()
                .any(|row| row.target() == PlannerDropTarget::Named(arm.binding))
        {
            return;
        }
        let result = Selected {
            environment,
            backing,
            loan: arm.loan.clone(),
            stale_backing: stale,
        };
        if pending.arms[index].replace(result).is_some() {
            self.named_callable_cleanup.pending = None;
        }
    }

    pub(super) fn observe_named_callable_transfer(&mut self, exit: ExpressionId) {
        if let Some(pending) = self.named_callable_cleanup.pending.as_deref_mut()
            && pending.witness.exit == Some(self.checker.unit_expression(exit))
        {
            if pending.early.is_some() {
                self.named_callable_cleanup.pending = None;
            } else if let [Some(left), Some(right)] = &pending.arms {
                let point = PlannerDropPoint::ControlTransfer(exit);
                // This actual argument-exit edge consumes its own copies. The
                // continuing argument edge still owns both guarded alternatives.
                pending.early = Some([left.clone().retire(point), right.clone().retire(point)]);
            }
        }
    }

    pub(super) fn finish_named_callable_cleanup(&mut self, call: ExpressionId) {
        let call = self.checker.unit_expression(call);
        if !self
            .named_callable_cleanup
            .pending
            .as_deref()
            .is_some_and(|p| p.witness.call == call)
        {
            return;
        }
        let Some(pending) = self.named_callable_cleanup.pending.take() else {
            return;
        };
        let Pending {
            witness,
            arms: [Some(left), Some(right)],
            early,
        } = *pending
        else {
            return;
        };
        let [left_transfer, right_transfer] = match (witness.exit, early) {
            (None, None) => [None, None],
            (Some(_), Some([left @ Some(_), right @ Some(_)])) => [left, right],
            _ => return,
        };
        let point = PlannerDropPoint::CallReturn(call.expression());
        let complete = |selected: Selected, at_transfer| {
            Some(Arm {
                stale_backing: selected.stale_backing,
                at_return: selected.retire(point)?,
                at_transfer,
            })
        };
        let (Some(left), Some(right)) = (
            complete(left, left_transfer),
            complete(right, right_transfer),
        ) else {
            return;
        };
        self.named_callable_cleanup.complete.insert(
            call,
            Some(Receipt {
                witness,
                arms: [left, right],
            }),
        );
    }
}

// A physical named environment taken by the original arm and the specific
// owner backing its one live shared capture. Each terminal edge takes these
// values from its scoped state, never from the merged flat fallback.
#[derive(Clone)]
struct Selected {
    environment: OwnedValue,
    backing: OwnedValue,
    loan: ActiveLoan,
    stale_backing: UnitDropFact,
}

impl Selected {
    fn retire(self, point: PlannerDropPoint) -> Option<[UnitIterationCleanupAction; 3]> {
        let (ActiveLoanOwner::Closure(formation), ActiveLoanTarget::Place(place)) =
            (self.loan.owner, self.loan.target)
        else {
            return None;
        };
        let source = place.root();
        if !place.is_root() || source != self.backing.symbol {
            return None;
        }
        let drop = |value: OwnedValue, closure| {
            UnitIterationCleanupAction::Drop(
                OwnerTeardown::Named {
                    symbol: value.symbol,
                    _closure: closure,
                }
                .fact(point, value.origin)
                .into_unit(formation.source_unit()),
            )
        };
        Some([
            super::owner_transport::capture::shared_capture_end_action(
                formation,
                UnitClosureCaptureSource::Symbol(source),
            ),
            drop(self.environment, Some(formation.expression())),
            drop(self.backing, None),
        ])
    }
}
