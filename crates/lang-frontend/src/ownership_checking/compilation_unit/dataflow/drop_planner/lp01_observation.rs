//! Test-only observation of one real planner CallReturn, before publication.
use super::{
    DropPlanner, PlannerDropPoint, ValueState, action_source::ActionHandle, model::OwnedValue,
};
use crate::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource, UnitDropFact,
        UnitDropPoint, UnitIterationCleanupAction as Action, UnitLoanFact, UnitLoanTarget,
    },
    parser::Expression,
    type_checking::UnitExpressionId,
};

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Scope {
    pub(super) root: UnitSymbolId,
    pub(super) birth: UnitExpressionId,
    pub(super) split: UnitExpressionId,
    pub(super) frame: usize,
}

pub(super) struct Probe {
    pub(super) call: UnitExpressionId,
    pub(super) result: Option<Observation>,
}

pub(super) struct Start {
    call: UnitExpressionId,
    formation: UnitExpressionId,
    capture: UnitSymbolId,
    scope: Scope,
    current: OwnedValue,
    owns_capture: bool,
    protected_capture: bool,
    loan: UnitLoanFact,
    temporary_drop: UnitDropFact,
    at: ActionHandle,
}

#[derive(Debug)]
pub(super) struct Observation {
    pub(super) scope: Scope,
    pub(super) capture: UnitSymbolId,
    pub(super) same_live_owner_after: bool,
    pub(super) owns_capture_before: bool,
    pub(super) protects_capture_before: bool,
    pub(super) nothing_pending_after: bool,
    pub(super) matches_exact_raw_cut: bool,
}

impl DropPlanner<'_, '_> {
    pub(super) fn lp01_before_call_return(
        &self,
        call: ExpressionId,
        state: &ValueState,
    ) -> Option<Start> {
        let qualified = self.checker.unit_expression(call);
        if self.lp01_observation.as_ref()?.call != qualified {
            return None;
        }
        let scope = self.partial_resource.fresh_loop.as_ref()?.lp01_test_scope();
        let current = state.values.get(state.position(scope.root)?)?.clone();
        if current.scope_depth != scope.frame {
            return None;
        }
        let Expression::Call { arguments, .. } = self
            .checker
            .parsed
            .ast()
            .expressions()
            .get(call)
            .ok()?
            .payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let formation = self.checker.unit_expression(argument.value);
        let mut captures = self.checker.captures_of(argument.value);
        let capture = captures.next()?;
        let UnitClosureCaptureSource::Symbol(symbol) = capture.source() else {
            return None;
        };
        if capture.mode() != ClosureCaptureMode::Shared
            || capture.effect() != ClosureCaptureEffect::Borrow
            || captures.next().is_some()
        {
            return None;
        }
        let mut loans = state.pending_loans.iter().filter_map(|slot| match &slot.0 {
            Action::EndCallLoan(loan) if loan.call() == qualified => Some(loan),
            _ => None,
        });
        let loan = loans.next()?.clone();
        if loan.argument() != formation
            || !matches!(loan.target(), UnitLoanTarget::Temporary(expr) if *expr == formation)
            || loans.next().is_some()
        {
            return None;
        }
        let mut temporaries = state.pending_temporaries.iter().filter_map(|pending| {
            pending.scoped_callable_drop(call, argument.value, PlannerDropPoint::CallReturn(call))
        });
        let temporary_drop = temporaries.next()?.into_unit(self.checker.source_unit);
        if temporaries.next().is_some() {
            return None;
        }
        Some(Start {
            call: qualified,
            formation,
            capture: symbol,
            scope,
            current,
            owns_capture: state.position(symbol).is_some(),
            protected_capture: state.pending_capture_borrows.iter().any(|pending| {
                pending.call == call
                    && pending.symbol == symbol
                    && pending.loop_depth == self.loop_boundaries.len()
            }),
            loan,
            temporary_drop,
            at: self.iteration_actions.finite_cleanup_checkpoint(),
        })
    }

    pub(super) fn lp01_after_call_return(&mut self, start: Option<Start>, state: &ValueState) {
        let Some(start) = start else { return };
        let end = self.iteration_actions.finite_cleanup_checkpoint();
        let point = UnitDropPoint::CallReturn(start.call);
        let actual = self
            .iteration_actions
            .exact_cleanup_cut::<3>([&start.at, &end], self.checker.source_unit);
        let same_live_owner_after = state.position(start.scope.root).is_some_and(|position| {
            let actual = &state.values[position];
            *actual == start.current
                && match (
                    &actual.indexed_generation,
                    &start.current.indexed_generation,
                ) {
                    (None, None) => true,
                    (Some(now), Some(before)) => std::sync::Arc::ptr_eq(now, before),
                    _ => false,
                }
        }) && self
            .partial_resource
            .fresh_loop
            .as_ref()
            .is_some_and(|watch| watch.lp01_test_scope() == start.scope);
        let nothing_pending_after =
            !state.pending_loans.iter().any(
                |slot| matches!(&slot.0, Action::EndCallLoan(fact) if fact.call() == start.call),
            ) && !state
                .pending_temporaries
                .iter()
                .any(|pending| pending.control == start.call.expression())
                && !state
                    .pending_capture_borrows
                    .iter()
                    .any(|pending| pending.call == start.call.expression());
        let matches_exact_raw_cut = actual
            == Some([
                (point, Action::EndCallLoan(start.loan)),
                (
                    point,
                    Action::EndCaptureLoan {
                        closure: start.formation,
                        source: UnitClosureCaptureSource::Symbol(start.capture),
                    },
                ),
                (point, Action::Drop(start.temporary_drop)),
            ]);
        let probe = self
            .lp01_observation
            .as_mut()
            .expect("opted-in test observation");
        assert!(
            probe
                .result
                .replace(Observation {
                    scope: start.scope,
                    capture: start.capture,
                    same_live_owner_after,
                    owns_capture_before: start.owns_capture,
                    protects_capture_before: start.protected_capture,
                    nothing_pending_after,
                    matches_exact_raw_cut,
                })
                .is_none(),
            "one actual CallReturn must be observed"
        );
    }
}
