//! Arm-local pending cleanup for an immediate computed callable.
//! The flat BranchExit cleanup is unchanged until a backend consumes the whole pair.
use super::super::computed_callee::Retirement;
use super::{
    DropPlanner, ExpressionId, PlannerDropPoint, PlannerDropTarget, ValueState,
    action_source::ActionSource, pending_call::PendingTemporary,
};
use crate::{
    ownership_checking::{
        LoanKind, OwnershipCheckingError, UnitClosureCaptureSource, UnitDropFact,
        UnitIterationCleanupAction,
    },
    source::Span,
    type_checking::UnitExpressionId,
};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Scope {
    pending: Option<PendingPair>,
    pub(super) complete: BTreeMap<UnitExpressionId, Option<Receipt>>,
}

struct PendingPair {
    retirement: Retirement,
    active: Option<usize>,
    arms: [Option<PendingArm>; 2],
}
struct PendingArm {
    pending: PendingTemporary,
    source_origin: Span,
    early: Option<UnitDropFact>,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Receipt {
    pub(in crate::ownership_checking::compilation_unit) retirement: Retirement,
    pub(in crate::ownership_checking::compilation_unit) arms: [Arm; 2],
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct Arm {
    pub(in crate::ownership_checking::compilation_unit) early: UnitDropFact,
    pub(in crate::ownership_checking::compilation_unit) at_return: UnitDropFact,
}

impl DropPlanner<'_, '_> {
    pub(in super::super) fn begin_computed_callee(&mut self, call: ExpressionId) {
        let call = self.checker.unit_expression(call);
        let Some(Some(retirement)) = self.checker.computed_callee_retirements.get(&call) else {
            return;
        };
        let duplicate = self.computed_callee.complete.insert(call, None).is_some();
        let nested = self.computed_callee.pending.take().is_some();
        if !duplicate && !nested {
            self.computed_callee.pending = Some(PendingPair {
                retirement: retirement.clone(),
                active: None,
                arms: [None, None],
            });
        }
    }

    pub(in super::super) fn computed_callee_arm_start(
        &mut self,
        split: ExpressionId,
        arm: usize,
        state: &ValueState,
    ) -> Option<usize> {
        let control = self.checker.unit_expression(split);
        let pair = self.computed_callee.pending.as_mut()?;
        if pair.retirement.split != control || state.position(pair.retirement.arms[arm].1).is_none()
        {
            return None;
        }
        if pair.active.replace(arm).is_some() {
            self.computed_callee.pending = None;
            return None;
        }
        Some(self.facts.len())
    }

    /// Executed from the actual owned-closure formation traversal, not syntax replay.
    pub(in super::super) fn computed_callee_formation(
        &mut self,
        expression: ExpressionId,
        state: &ValueState,
    ) -> Result<(), OwnershipCheckingError> {
        let Some(pair) = self.computed_callee.pending.as_ref() else {
            return Ok(());
        };
        let Some(index) = pair.active else {
            return Ok(());
        };
        let (formation, symbol) = pair.retirement.arms[index];
        if formation != self.checker.unit_expression(expression) {
            return Ok(());
        }
        let mut captures = self.checker.captures_of(expression);
        if !captures.next().is_some_and(|capture| {
            capture.source() == UnitClosureCaptureSource::Symbol(symbol)
                && capture.borrow_kind() == Some(LoanKind::Shared)
                && capture.reference_span() == pair.retirement.origins[index]
        }) || captures.next().is_some()
        {
            return Ok(());
        }
        let Some(source) = state.position(symbol).map(|slot| &state.values[slot]) else {
            return Ok(());
        };
        let origin = self
            .checker
            .parsed
            .ast()
            .expressions()
            .get(expression)?
            .span();
        let pending = self.make_pending_temporary(
            pair.retirement.call.expression(),
            expression,
            origin,
            false,
            state,
        )?;
        let pair = self.computed_callee.pending.as_mut().expect("active pair");
        if pair.arms[index]
            .replace(PendingArm {
                pending,
                source_origin: source.origin,
                early: None,
            })
            .is_some()
        {
            self.computed_callee.pending = None;
        }
        Ok(())
    }

    pub(in super::super) fn computed_callee_arm_finish(
        &mut self,
        split: ExpressionId,
        arm: usize,
        tail: Option<ExpressionId>,
        baseline: Option<usize>,
    ) {
        let Some(base) = baseline else { return };
        let Some(pair) = self.computed_callee.pending.as_mut() else {
            return;
        };
        if pair.retirement.split != self.checker.unit_expression(split)
            || pair.active.take() != Some(arm)
        {
            return;
        }
        let Some(tail) = tail else { return };
        let (formation, symbol) = pair.retirement.arms[arm];
        let Some(pending) = pair.arms[arm].as_mut() else {
            return;
        };
        let ast = self.checker.parsed.ast();
        let ungroup = |mut ex| {
            while let crate::parser::Expression::Group { expression } =
                ast.expressions().get(ex).ok()?.payload()
            {
                ex = *expression;
            }
            Some(ex)
        };
        let mut candidates = self.facts[base..]
            .iter()
            .filter(|fact| {
                fact.target() == PlannerDropTarget::Named(symbol)
                    && fact.point()
                        == PlannerDropPoint::BranchExit {
                            control: split,
                            branch: arm,
                        }
            })
            .map(|fact| fact.into_unit(self.checker.source_unit));
        let Some(early) = candidates.next() else {
            return;
        };
        if candidates.next().is_none()
            && ungroup(tail) == Some(formation.expression())
            && early.value_origin() == pending.source_origin
        {
            pending.early = Some(early);
        }
    }

    pub(in super::super) fn finish_computed_callee(&mut self, call: ExpressionId) {
        if !self
            .computed_callee
            .pending
            .as_ref()
            .is_some_and(|pending| pending.retirement.call == self.checker.unit_expression(call))
        {
            return;
        }
        let Some(PendingPair {
            retirement,
            active: None,
            arms: [Some(left), Some(right)],
        }) = self.computed_callee.pending.take()
        else {
            return;
        };
        let point = PlannerDropPoint::CallReturn(call);
        let finish = |arm: PendingArm, formation: UnitExpressionId| {
            let fact = arm
                .pending
                .scoped_callable_drop(call, formation.expression(), point)?;
            let at_return = fact.into_unit(self.checker.source_unit);
            let mut sink = ActionSource::default();
            sink.push((point, UnitIterationCleanupAction::Drop(at_return)));
            sink.newly_recorded_drop(0, point, at_return)?;
            Some(Arm {
                early: arm.early?,
                at_return,
            })
        };
        let Some(left) = finish(left, retirement.arms[0].0) else {
            return;
        };
        let Some(right) = finish(right, retirement.arms[1].0) else {
            return;
        };
        self.computed_callee.complete.insert(
            retirement.call,
            Some(Receipt {
                retirement,
                arms: [left, right],
            }),
        );
    }
}
