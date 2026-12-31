//! 普通结果交付 Borrow operand：明确 source handoff 与 outer CallReturn。
use super::{ActiveLoanOwner, Checker, Flows, OwnershipCheckingError};
use crate::{
    ast::ExpressionId,
    diagnostic::codes,
    ownership_checking::{
        BorrowCallUseFact, BorrowSourceLoan, LoanKind, UnitDropPoint as DropPoint,
        UnitLoanTarget as LoanTarget,
    },
    type_checking::{
        CallableResultSource, Copyability, ParameterMode, UnitCallTarget, UnitExpressionId,
        UnitTypeId, UnitTypeKind,
    },
};

#[cfg(test)]
pub(super) mod copy_test_observation;
mod map_argument;
mod map_receiver;
mod member_return;
pub(super) mod normal_member;
mod result_read;
#[cfg(test)]
pub(super) mod return_argument_probe;
pub(super) mod return_argument_shape;

pub(super) type DirectBorrowUse = BorrowCallUseFact<
    UnitExpressionId,
    crate::name_resolution::UnitSymbolId,
    LoanTarget,
    DropPoint,
>;
pub(super) type ResultRead =
    crate::ownership_checking::BorrowReadFact<UnitExpressionId, LoanTarget>;
type ReturnCandidate = (ExpressionId, ExpressionId, Option<ExpressionId>);

/// An actual direct handoff in local flow, not yet a planner fact.
pub(super) struct StagedBorrowCallUse {
    use_fact: DirectBorrowUse,
    early: Option<ReturnCandidate>,
}

impl StagedBorrowCallUse {
    /// The pending first argument can borrow the exact already-transferred
    /// backing, without making the use visible to the drop planner.
    pub(super) fn member_child_use(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
    ) -> Option<&DirectBorrowUse> {
        (self.early.is_some()
            && self.use_fact.call() == call
            && self.use_fact.argument() == argument
            && self.use_fact.end_point() == DropPoint::CallReturn(call)
            && matches!(self.use_fact.origin(), LoanTarget::Place(place) if place.is_root()))
        .then_some(&self.use_fact)
    }

    pub(super) fn publish(self, checker: &mut Checker<'_>) {
        if let Some(control) = self.early {
            checker
                .return_borrow_candidates
                .insert((self.use_fact.call(), self.use_fact.argument()), control);
        }
        checker.borrow_results.call_uses.push(self.use_fact);
    }
}

impl Checker<'_> {
    pub(super) fn borrow_call_argument(
        &self,
        call: ExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
        scoped_member: bool,
    ) -> Option<(ExpressionId, bool)> {
        let expression = self.borrow_result_call(argument)?;
        if let Some(map) = self
            .typed
            .map_require_value(self.unit_expression(expression))
        {
            return self
                .map_borrow_argument(call, argument, parameter, *map)
                .then_some((expression, false));
        }
        let actual = self.typed.expression_type(self.unit_expression(argument))?;
        let copies = actual != parameter
            && matches!(
                self.typed.types().get(parameter),
                Some(UnitTypeKind::Nullable(_))
            );
        if copies
            && !(self.typed.copyability(actual) == Copyability::Copyable
                && matches!(self.typed.types().get(parameter), Some(UnitTypeKind::Nullable(inner)) if *inner == actual))
        {
            return None;
        }
        // A nullable conversion cannot be handed off as a stable source loan.
        let source = self.borrowed_call_source(expression)?;
        let outer = self.typed.call(self.unit_expression(call))?;
        let nested_return = self.is_nested_return_argument(call, expression, source);
        if (outer.result_source() != CallableResultSource::Owned && !nested_return)
            || (outer.receiver().is_some()
                && !scoped_member
                && self
                    .singleton_borrow_prefix(
                        self.unit_expression(call),
                        self.unit_expression(argument),
                    )
                    .is_none())
            || !(matches!(
                outer.target(),
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
            ) || outer.prints_line())
            || (!nested_return && !self.borrow_call_shape_allows(call, argument))
        {
            return None;
        }
        let inner = self.typed.call(self.unit_expression(expression))?;
        if inner.borrow_return().is_none()
            || !matches!(
                inner.target(),
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
            )
            || inner.receiver().is_some_and(|receiver| {
                !(receiver.mode() == ParameterMode::Borrow
                    && inner.borrow_return().is_some_and(|contract| {
                        contract.origin() == crate::type_checking::BorrowReturnOrigin::Receiver
                    }))
            })
            || inner
                .arguments()
                .iter()
                .any(|argument| argument.mode() == ParameterMode::Inout)
        {
            return None;
        }
        // 暂不延长 temporary source，也不借此放行嵌套结果再次成为来源。
        let place = self.place(source).ok()??;
        self.borrow_call_source_supported(&place)
            .then_some((expression, copies))
    }

    pub(super) fn borrow_call_shape_allows(
        &self,
        call: ExpressionId,
        argument: ExpressionId,
    ) -> bool {
        self.straight_borrow_call_shape(call)
            || self.early_borrow_return_candidate(call, argument).is_some()
            || self.accepts_conditional_left(call, argument)
    }

    fn straight_borrow_call_shape(&self, call: ExpressionId) -> bool {
        self.borrow_argument_admission_index()
            .allows(self.parsed, call)
    }

    fn borrow_argument_admission_index(&self) -> &super::borrow_call_admission::AdmissionIndex {
        self.borrow_call_admission.get_or_init(|| {
            super::borrow_call_admission::AdmissionIndex::new(self.parsed, |expression| {
                self.is_nothing_expression(self.unit_expression(expression))
            })
        })
    }

    fn borrow_call_source_supported(
        &self,
        place: &crate::ownership_checking::UnitOwnershipPlace,
    ) -> bool {
        !self
            .bindings
            .get(&place.root())
            .is_some_and(|binding| binding.kind() == super::OwnershipBindingKind::Exclusive)
            && self.symbol_kind(place.root()) != Some(crate::name_resolution::SymbolKind::Field)
    }

    pub(super) fn record_borrow_call_use(
        &mut self,
        call: ExpressionId,
        argument: ExpressionId,
        expression: ExpressionId,
        copies: bool,
        loan_start: usize,
        flows: &mut Flows,
    ) -> Result<(), OwnershipCheckingError> {
        if let Some(staged) =
            self.stage_borrow_call_use(call, argument, expression, copies, loan_start, flows)?
        {
            staged.publish(self);
        }
        Ok(())
    }

    pub(super) fn stage_borrow_call_use(
        &mut self,
        call: ExpressionId,
        argument: ExpressionId,
        expression: ExpressionId,
        copies: bool,
        loan_start: usize,
        flows: &mut Flows,
    ) -> Result<Option<StagedBorrowCallUse>, OwnershipCheckingError> {
        let Some(state) = flows.next.as_mut() else {
            return Ok(None);
        };
        if let Some(map) = self
            .typed
            .map_require_value(self.unit_expression(expression))
            .copied()
        {
            if !copies
                && let Some(staged) =
                    self.stage_map_borrow_argument(call, argument, map, loan_start, state)
            {
                return Ok(Some(staged));
            }
            return self
                .emit_borrow_binding_diagnostic(
                    codes::UNSUPPORTED_BORROW_FLOW,
                    "Map borrow argument has no proven synchronous source handoff",
                    self.parsed.ast().expressions().get(expression)?.span(),
                )
                .map(|()| None);
        }
        let source = self.borrowed_call_source(expression);
        let place = source
            .map(|source| self.place(source))
            .transpose()?
            .flatten();
        let early = (!copies)
            .then(|| self.early_borrow_return_candidate(call, argument))
            .flatten();
        let exact_wrapper = self.qualified_range_first_list_delivery(call, argument, expression);
        let nested_return =
            source.is_some_and(|source| self.is_nested_return_argument(call, expression, source));
        let source_loan = source.and_then(|argument| {
            let call_id = self.unit_expression(expression);
            let argument_id = self.unit_expression(argument);
            let matches = |loan: &&crate::ownership_checking::UnitLoanFact| {
                #[cfg(test)]
                return_argument_probe::record_registration_work(2);
                loan.call() == call_id
                    && loan.argument() == argument_id
                    && loan.kind() == LoanKind::Shared
            };
            // Only the existing bounded route authenticates a direct source
            // with one stable argument contract. Its begin span does not vary
            // if the same source node has already been visited. Other providers
            // and absent or ambiguous appends retain the existing lookup.
            if exact_wrapper || nested_return {
                let mut rows = self.loans.get(loan_start..)?.iter().filter(matches);
                let one = rows.next()?;
                return rows.next().is_none().then_some(one);
            }
            if early.is_some()
                && let Some(window) = self.loans.get(loan_start..)
            {
                let mut rows = window.iter().filter(matches);
                if let Some(loan) = rows.next()
                    && rows.next().is_none()
                {
                    return Some(loan);
                }
            }
            self.loans.iter().find(matches)
        });
        let Some((place, source_loan)) = place.zip(source_loan) else {
            return self
                .emit_borrow_binding_diagnostic(
                    codes::UNSUPPORTED_BORROW_FLOW,
                    "borrow argument has no proven stable source loan",
                    self.parsed.ast().expressions().get(expression)?.span(),
                )
                .map(|()| None);
        };
        let origin = self.canonical_borrow_place(&place, state);
        if !self.borrow_call_source_supported(&origin) {
            return self
                .emit_borrow_binding_diagnostic(
                    codes::UNSUPPORTED_BORROW_FLOW,
                    "borrow argument receiver or inout source continuation is not yet proven",
                    self.parsed.ast().expressions().get(expression)?.span(),
                )
                .map(|()| None);
        }
        let parent = state
            .borrow_bindings
            .contains_key(&place.root())
            .then_some(place.root());
        let begin = source_loan.begin_span();
        let source_loan = BorrowSourceLoan {
            call: self.unit_expression(expression),
            argument: source_loan.argument(),
        };
        let scoped = !copies
            && super::inline_range_custody::nested_range_binding::is_transport_edge(
                self,
                self.unit_expression(call),
                self.unit_expression(argument),
                source_loan,
            );
        if scoped
            && state
                .loans
                .iter()
                .filter(|loan| {
                    loan.owner == ActiveLoanOwner::Call(source_loan.call()) && loan.origin == begin
                })
                .count()
                != 1
        {
            return self
                .emit_borrow_binding_diagnostic(
                    codes::UNSUPPORTED_BORROW_FLOW,
                    "selected borrow transport requires exactly one original active loan",
                    self.parsed.ast().expressions().get(expression)?.span(),
                )
                .map(|()| None);
        }
        let mut transferred = false;
        state.loans.retain_mut(|loan| {
            if loan.owner != ActiveLoanOwner::Call(self.unit_expression(expression))
                || loan.origin != begin
            {
                return true;
            }
            transferred = true;
            if copies {
                #[cfg(test)]
                copy_test_observation::copy_removing(
                    loan,
                    self.unit_expression(call),
                    self.unit_expression(argument),
                    source_loan.argument(),
                );
                return false;
            }
            loan.owner = ActiveLoanOwner::Call(self.unit_expression(call));
            true
        });
        if !transferred {
            return self
                .emit_borrow_binding_diagnostic(
                    codes::UNSUPPORTED_BORROW_FLOW,
                    "borrow argument source handoff is not proven",
                    self.parsed.ast().expressions().get(expression)?.span(),
                )
                .map(|()| None);
        }
        if scoped {
            super::inline_range_custody::nested_range_binding::record_transport(
                self,
                state,
                self.unit_expression(call),
                source_loan,
                LoanTarget::Place(origin),
                begin,
            );
            return Ok(None);
        }
        Ok(Some(StagedBorrowCallUse {
            early,
            use_fact: BorrowCallUseFact {
                expression: self.unit_expression(expression),
                call: self.unit_expression(call),
                argument: self.unit_expression(argument),
                source_loan,
                origin: LoanTarget::Place(origin),
                parent,
                end_point: if copies {
                    DropPoint::AfterExpression(self.unit_expression(argument))
                } else {
                    DropPoint::CallReturn(self.unit_expression(call))
                },
            },
        }))
    }

    pub(super) fn borrow_call_use(
        &self,
        call: ExpressionId,
        argument: ExpressionId,
    ) -> Option<
        &BorrowCallUseFact<
            UnitExpressionId,
            crate::name_resolution::UnitSymbolId,
            LoanTarget,
            DropPoint,
        >,
    > {
        self.borrow_results.call_uses.iter().find(|fact| {
            fact.call() == self.unit_expression(call)
                && fact.argument() == self.unit_expression(argument)
        })
    }
}
