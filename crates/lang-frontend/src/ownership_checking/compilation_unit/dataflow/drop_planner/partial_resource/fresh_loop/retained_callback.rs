//! Scoped FE observation of a single directly borrowed callback. No ordinary handoff.
use super::super::super::{
    Checker, DropPlanner, OwnedValue, PlannerDropPoint, ValueState, action_source::ActionHandle,
};
use super::{TransferExit, Watch, arm_expression};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::{DeclarationId, UnitSymbolId},
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, MixedLoopRetainedCallback,
        UnitClosureCaptureSource, UnitDropPoint, UnitIterationCleanupAction as Action,
        UnitLoanFact, UnitLoanTarget,
    },
    parser::Expression,
    type_checking::{
        BuiltinType, ExpressionCategory, ParameterMode, UnitCallTarget, UnitExpressionId,
        UnitTypeKind,
    },
};

#[derive(Clone, Copy)]
pub(super) struct Site {
    pub(super) call: UnitExpressionId,
    formation: UnitExpressionId,
    declaration: DeclarationId,
}

pub(super) struct Observation {
    pub(super) before: OwnedValue,
    pub(super) receipt: MixedLoopRetainedCallback,
}

pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct BeforeReturn {
    site: Site,
    before: OwnedValue,
    loan: UnitLoanFact,
    drop: crate::ownership_checking::UnitDropFact,
    at: ActionHandle,
}

pub(super) fn find_site(
    checker: &Checker<'_>,
    arms: [StatementId; 2],
    root: UnitSymbolId,
) -> Option<Site> {
    let mut candidates = arms.into_iter().filter_map(|arm| {
        let call = arm_expression(checker, arm)?;
        let node = checker
            .parsed
            .ast()
            .expressions()
            .get(call.expression())
            .ok()?;
        let Expression::Call { arguments, .. } = node.payload() else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let formation = checker.unit_expression(argument.value);
        if !matches!(
            checker
                .parsed
                .ast()
                .expressions()
                .get(argument.value)
                .ok()?
                .payload(),
            Expression::Lambda { .. }
        ) {
            return None;
        }
        let descriptor = checker.typed.call(call)?;
        let UnitCallTarget::Declaration(declaration) = descriptor.target() else {
            return None;
        };
        let declaration_row = checker
            .names
            .index()
            .declarations()
            .get(declaration.index())?;
        let callable = checker
            .typed
            .signatures()
            .declaration(declaration)?
            .callable()?;
        let builtin_unit = checker.typed.types().builtin(BuiltinType::Unit)?;
        let [formal] = callable.parameters() else {
            return None;
        };
        let [mapping] = descriptor.arguments() else {
            return None;
        };
        if declaration_row.id() != declaration
            || declaration_row.source_unit() != checker.source_unit
            || !callable.has_body()
            || descriptor.receiver().is_some()
            || !descriptor.instance().type_arguments().is_empty()
            || descriptor.return_type() != builtin_unit
            || descriptor.borrow_return().is_some()
            || checker.typed.expression_falls_through(call) != Some(true)
            || mapping.parameter_index() != 0
            || mapping.argument_index() != 0
            || mapping.mode() != ParameterMode::Borrow
            || mapping.category() != ExpressionCategory::Temporary
            || mapping.crosses_thread()
            || formal.mode() != ParameterMode::Borrow
            || formal.ty() != mapping.parameter_type()
        {
            return None;
        }
        if !matches!(checker.typed.types().get(mapping.parameter_type()),
            Some(UnitTypeKind::Function { parameters, return_type, .. })
                if parameters.is_empty() && *return_type == builtin_unit)
        {
            return None;
        }
        let mut captures = checker.captures_of(argument.value);
        let capture = captures.next()?;
        if capture.mode() != ClosureCaptureMode::Shared
            || capture.effect() != ClosureCaptureEffect::Borrow
            || capture.borrow_kind() != Some(LoanKind::Shared)
            || capture.source() != UnitClosureCaptureSource::Symbol(root)
            || captures.next().is_some()
        {
            return None;
        }
        Some(Site {
            call,
            formation,
            declaration,
        })
    });
    let candidate = candidates.next()?;
    candidates.next().is_none().then_some(candidate)
}

impl Watch {
    // The original ordinary one-peer callback remains Continue-only.
    // A bare Break is additionally eligible only for the existing checked
    // one invariant/one younger peer compound. The actual return cut, split,
    // transfer and real outside-loop exit still authenticate independently.
    pub(super) fn retained_callback_transfer_allowed(&self, role: TransferExit) -> bool {
        role == TransferExit::Continue
            || (self.peer.is_some() && self.second_peer.is_some() && self.outer.is_none())
            || (role == TransferExit::Break
                && self.composite_outer.is_some()
                && self.outer.is_none()
                && self.peer.is_some()
                && self.second_peer.is_none())
    }

    pub(super) fn authenticated_retained_arm(
        &self,
        output: UnitExpressionId,
        root: &OwnedValue,
    ) -> bool {
        self.callback.as_ref().is_some_and(|record| {
            !self.callback_ambiguous
                && record.receipt.call == output
                && same_live_value(root, &record.before)
        })
    }
}

impl DropPlanner<'_, '_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn observe_retained_callback_birth(
        &mut self,
        symbol: UnitSymbolId,
        initializer: ExpressionId,
        state: &ValueState,
    ) {
        let Some(watch) = self.partial_resource.fresh_loop.as_mut() else {
            return;
        };
        for peer in [watch.peer.as_mut(), watch.second_peer.as_mut()]
            .into_iter()
            .flatten()
        {
            if symbol == peer.root
                && self.checker.unit_expression(initializer) == peer.formation
                && self.loop_boundaries == [watch.frame - 1]
                && let Some(actual) = state
                    .position(symbol)
                    .and_then(|index| state.values.get(index))
                && actual.scope_depth == watch.frame
                && actual.declaration == peer.marker
                && actual.origin == peer.marker
            {
                watch.callback_ambiguous |= peer.value.replace(actual.clone()).is_some();
                return;
            }
        }
        if watch.callback_site.is_none()
            || symbol != watch.root
            || self.checker.unit_expression(initializer) != watch.formed
            || self.loop_boundaries != [watch.frame - 1]
        {
            return;
        }
        if let Some(actual) = state
            .position(symbol)
            .and_then(|index| state.values.get(index))
            && actual.scope_depth == watch.frame
        {
            watch.callback_ambiguous |= watch.callback_birth.replace(actual.clone()).is_some();
        }
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn before_retained_callback_return(
        &mut self,
        id: ExpressionId,
        values: &ValueState,
    ) -> Option<BeforeReturn> {
        let call = self.checker.unit_expression(id);
        let watch = self.partial_resource.fresh_loop.as_mut()?;
        let site = watch.callback_site.filter(|site| site.call == call)?;
        watch.callback_ambiguous |= watch.saw_callback;
        watch.saw_callback = true;
        if watch.callback_ambiguous
            || watch
                .expected
                .is_none_or(|expected| !watch.retained_callback_transfer_allowed(expected.role))
            || self.loop_boundaries != [watch.frame - 1]
            || !self.checker.entered_calls.contains(&call)
            || self.checker.call_dispatch.get(&call) != Some(&true)
            || !self.checker.completed_arguments.contains(&site.formation)
        {
            return None;
        }
        let before = watch.callback_values(values)?;
        if before.symbol != watch.root
            || before.scope_depth != watch.frame
            || !same_live_value(before, watch.callback_birth.as_ref()?)
        {
            return None;
        }
        let mut protected = values
            .pending_capture_borrows
            .iter()
            .filter(|row| row.call == id);
        let capture = protected.next()?;
        if capture.symbol != watch.root
            || capture.loop_depth != self.loop_boundaries.len()
            || protected.next().is_some()
        {
            return None;
        }
        let mut loans = values
            .pending_loans
            .iter()
            .filter_map(|slot| match &slot.0 {
                Action::EndCallLoan(loan) if loan.call() == call => Some(loan),
                _ => None,
            });
        let loan = loans.next()?.clone();
        if loan.kind() != LoanKind::Shared
            || loan.argument() != site.formation
            || !matches!(loan.target(), UnitLoanTarget::Temporary(target) if *target == site.formation)
            || loans.next().is_some()
        {
            return None;
        }
        let mut temporaries = values
            .pending_temporaries
            .iter()
            .filter(|row| row.control == id);
        let drop = temporaries
            .next()?
            .scoped_callable_drop(
                id,
                site.formation.expression(),
                PlannerDropPoint::CallReturn(id),
            )?
            .into_unit(self.checker.source_unit);
        if temporaries.next().is_some() {
            return None;
        }
        Some(BeforeReturn {
            site,
            before: before.clone(),
            loan,
            drop,
            at: self.iteration_actions.finite_cleanup_checkpoint(),
        })
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn after_retained_callback_return(
        &mut self,
        observation: Option<BeforeReturn>,
        values: &ValueState,
    ) {
        let Some(observation) = observation else {
            return;
        };
        let Some(watch) = self.partial_resource.fresh_loop.as_mut() else {
            return;
        };
        let call = observation.site.call;
        let form = observation.site.formation;
        let point = UnitDropPoint::CallReturn(call);
        if watch.callback_ambiguous
            || watch.callback.is_some()
            || watch
                .callback_site
                .is_none_or(|site| site.call != call || site.formation != form)
            || watch.root != observation.before.symbol
            || self.loop_boundaries != [watch.frame - 1]
            || !watch
                .callback_values(values)
                .is_some_and(|value| same_live_value(value, &observation.before))
            || values
                .pending_loans
                .iter()
                .any(|slot| matches!(&slot.0, Action::EndCallLoan(loan) if loan.call() == call))
            || values
                .pending_temporaries
                .iter()
                .any(|row| row.control == call.expression())
            || values
                .pending_capture_borrows
                .iter()
                .any(|row| row.call == call.expression())
        {
            return;
        }
        let end = self.iteration_actions.finite_cleanup_checkpoint();
        let Some(rows) = self
            .iteration_actions
            .exact_cleanup_cut::<3>([&observation.at, &end], self.checker.source_unit)
        else {
            return;
        };
        if rows
            != [
                (point, Action::EndCallLoan(observation.loan.clone())),
                (
                    point,
                    Action::EndCaptureLoan {
                        closure: form,
                        source: UnitClosureCaptureSource::Symbol(watch.root),
                    },
                ),
                (point, Action::Drop(observation.drop)),
            ]
        {
            return;
        }
        watch.callback = Some(Observation {
            before: observation.before,
            receipt: MixedLoopRetainedCallback {
                call,
                formation: form,
                consumer: observation.site.declaration,
                root: watch.root,
                birth: watch.formed,
                frame: watch.frame,
                loan: observation.loan,
                environment_drop: observation.drop,
            },
        });
    }
}

pub(super) fn same_live_value(left: &OwnedValue, right: &OwnedValue) -> bool {
    left == right
        && match (&left.indexed_generation, &right.indexed_generation) {
            (None, None) => true,
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
            _ => false,
        }
}
