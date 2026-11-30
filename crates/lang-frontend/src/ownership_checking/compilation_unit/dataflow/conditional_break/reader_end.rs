//! Actual same-analysis Borrow reader acquires and returns, not outer holder cleanup.
use super::*;
use crate::{
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitClosureCaptureDescriptor,
        UnitClosureCaptureSource, UnitDropPoint, UnitIterationCleanupAction, UnitLoanAction,
        UnitLoanActionId, UnitLoanActionObservation, UnitLoanFact,
    },
    parser::Expression,
    type_checking::{BuiltinType, UnitCallTarget, UnitStatementId, UnitTypeId, UnitTypeKind},
};

pub(super) struct ReaderEnds([Reader; 2]);

struct Reader {
    capture: UnitClosureCaptureDescriptor,
    body: UnitStatementId,
    callable_type: UnitTypeId,
    target: DeclarationId,
    root: UnitSymbolId,
    loan: UnitLoanFact,
    begin: UnitLoanActionId,
    end: UnitLoanActionId,
}

impl ReaderEnds {
    pub(super) fn collect(
        checker: &Checker<'_>,
        receipt: &ScopedBreakReceipt,
        observations: &[UnitLoanActionObservation],
    ) -> Option<Self> {
        let (item, captures) = receipt.reader_formations();
        let source = checker.source_unit;
        let mut declarations = checker
            .names
            .index()
            .declarations()
            .iter()
            .filter(|declaration| {
                declaration.source_unit() == source && declaration.root() == item.item()
            });
        let owner = declarations
            .next()
            .filter(|_| declarations.next().is_none())?
            .id();
        let observation = matching_source(observations, source)?;
        let checked = |capture: UnitClosureCaptureDescriptor| {
            let lambda = capture.lambda();
            let UnitClosureCaptureSource::Symbol(root) = capture.source() else {
                return None;
            };
            let Expression::Lambda {
                body,
                parameters,
                move_span: None,
                ..
            } = checker
                .parsed
                .ast()
                .expressions()
                .get(lambda.expression())
                .ok()?
                .payload()
            else {
                return None;
            };
            let callable_type = checker.typed.expression_type(lambda)?;
            let UnitTypeKind::Function {
                parameters: formals,
                return_type,
                ..
            } = checker.typed.types().get(callable_type)?
            else {
                return None;
            };
            let mut observed = checker.captures_of(lambda.expression());
            if item.source_unit() != source
                || lambda.source_unit() != source
                || !checker.visited_lambdas.contains(&lambda)
                || !parameters.is_empty()
                || !formals.is_empty()
                || checker.typed.types().get(*return_type)
                    != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
                || observed.next() != Some(capture)
                || observed.next().is_some()
                || capture.mode() != ClosureCaptureMode::Shared
                || capture.effect() != ClosureCaptureEffect::Borrow
                || capture.borrow_kind() != Some(LoanKind::Shared)
                || checker.typed.symbol_type(root) != Some(capture.ty())
            {
                return None;
            }
            let body = UnitStatementId::new(source, *body);
            let (call, loan) =
                super::super::rotation_candidate::declaration::checked_borrow_reader(
                    checker,
                    owner,
                    body,
                    root,
                    capture.ty(),
                )?;
            let UnitCallTarget::Declaration(target) = call.target() else {
                return None;
            };
            let (begin, end) = checked_action_pair(observation, &loan)?;
            Some(Reader {
                capture,
                body,
                callable_type,
                target,
                root,
                loan,
                begin,
                end,
            })
        };
        let [left, right] = captures.map(checked);
        let result = Self([left?, right?]);
        result.revalidates(receipt, observations).then_some(result)
    }

    pub(super) fn calls_were_entered(
        &self,
        was_entered: impl Fn(crate::type_checking::UnitExpressionId) -> bool,
    ) -> bool {
        self.0.iter().all(|reader| was_entered(reader.loan.call()))
    }

    pub(super) fn revalidates(
        &self,
        receipt: &ScopedBreakReceipt,
        observations: &[UnitLoanActionObservation],
    ) -> bool {
        let (item, captures) = receipt.reader_formations();
        let Some(observation) = matching_source(observations, item.source_unit()) else {
            return false;
        };
        let [left, right] = &self.0;
        left.target == right.target
            && left.callable_type == right.callable_type
            && left.body != right.body
            && left.loan.call() != right.loan.call()
            && left.root != right.root
            && self.0.iter().zip(captures).all(|(row, capture)| {
                row.capture == capture
                    && row.body.source_unit() == item.source_unit()
                    && observation.action(&row.begin)
                        == Some(&UnitLoanAction::Begin(row.loan.clone()))
                    && observation.action(&row.end) == Some(&end_of(&row.loan))
            })
    }

    pub(super) fn refine_reader(
        &self,
        side: usize,
    ) -> Option<(
        UnitClosureCaptureDescriptor,
        UnitStatementId,
        UnitTypeId,
        DeclarationId,
        &UnitLoanFact,
    )> {
        let reader = self.0.get(side)?;
        Some((
            reader.capture,
            reader.body,
            reader.callable_type,
            reader.target,
            &reader.loan,
        ))
    }
}

fn matching_source(
    observations: &[UnitLoanActionObservation],
    source: SourceUnitId,
) -> Option<&UnitLoanActionObservation> {
    let mut rows = observations
        .iter()
        .filter(|observation| observation.source() == source);
    rows.next().filter(|_| rows.next().is_none())
}

fn end_of(loan: &UnitLoanFact) -> UnitLoanAction {
    UnitLoanAction::Cleanup {
        point: UnitDropPoint::CallReturn(loan.call()),
        action: UnitIterationCleanupAction::EndCallLoan(loan.clone()),
    }
}

/// Exact Begin and CallReturn End from one original action observation.
pub(in crate::ownership_checking::compilation_unit::dataflow) fn checked_action_pair(
    observation: &UnitLoanActionObservation,
    loan: &UnitLoanFact,
) -> Option<(UnitLoanActionId, UnitLoanActionId)> {
    if observation.source() != loan.call().source_unit() {
        return None;
    }
    let mut begins = observation.actions().iter().enumerate().filter(|(_, action)|
        matches!(action, UnitLoanAction::Begin(actual) if actual.call() == loan.call()));
    let (begin, begin_action) = begins.next().filter(|_| begins.next().is_none())?;
    let mut ends = observation
        .actions()
        .iter()
        .enumerate()
        .filter(|(_, action)| {
            matches!(action, UnitLoanAction::Cleanup {
            action: UnitIterationCleanupAction::EndCallLoan(actual), ..
        } if actual.call() == loan.call())
        });
    let (end, end_action) = ends.next().filter(|_| ends.next().is_none())?;
    if begin >= end
        || begin_action != &UnitLoanAction::Begin(loan.clone())
        || end_action != &end_of(loan)
    {
        return None;
    }
    Some((observation.action_id(begin)?, observation.action_id(end)?))
}
