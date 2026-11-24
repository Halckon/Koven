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
#[cfg(test)]
pub(super) mod return_argument_probe;
mod return_argument_shape;

impl Checker<'_> {
    pub(super) fn borrow_call_argument(
        &self,
        call: ExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
    ) -> Option<(ExpressionId, bool)> {
        let expression = self.borrow_result_call(argument)?;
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
        if outer.result_source() != CallableResultSource::Owned
            || outer.receiver().is_some()
            || !matches!(
                outer.target(),
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
            )
            || !self.borrow_call_shape_allows(call, argument)
        {
            return None;
        }
        let inner = self.typed.call(self.unit_expression(expression))?;
        if inner.borrow_return().is_none()
            || !matches!(
                inner.target(),
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
            )
            || inner.receiver().is_some()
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
        self.borrow_call_admission
            .get_or_init(|| {
                super::borrow_call_admission::AdmissionIndex::new(self.parsed, |expression| {
                    self.is_nothing_expression(self.unit_expression(expression))
                })
            })
            .allows(self.parsed, call)
            || self.early_borrow_return_candidate(call, argument).is_some()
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
        flows: &mut Flows,
    ) -> Result<(), OwnershipCheckingError> {
        let Some(state) = flows.next.as_mut() else {
            return Ok(());
        };
        let source = self.borrowed_call_source(expression);
        let place = source
            .map(|source| self.place(source))
            .transpose()?
            .flatten();
        let source_loan = source.and_then(|argument| {
            self.loans.iter().find(|loan| {
                loan.call() == self.unit_expression(expression)
                    && loan.argument() == self.unit_expression(argument)
                    && loan.kind() == LoanKind::Shared
            })
        });
        let Some((place, source_loan)) = place.zip(source_loan) else {
            return self.emit_borrow_binding_diagnostic(
                codes::UNSUPPORTED_BORROW_FLOW,
                "borrow argument has no proven stable source loan",
                self.parsed.ast().expressions().get(expression)?.span(),
            );
        };
        let origin = self.canonical_borrow_place(&place, state);
        if !self.borrow_call_source_supported(&origin) {
            return self.emit_borrow_binding_diagnostic(
                codes::UNSUPPORTED_BORROW_FLOW,
                "borrow argument receiver or inout source continuation is not yet proven",
                self.parsed.ast().expressions().get(expression)?.span(),
            );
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
            return self.emit_borrow_binding_diagnostic(
                codes::UNSUPPORTED_BORROW_FLOW,
                "borrow argument source handoff is not proven",
                self.parsed.ast().expressions().get(expression)?.span(),
            );
        }
        if !copies && let Some(control) = self.early_borrow_return_candidate(call, argument) {
            self.return_borrow_candidates.insert(
                (self.unit_expression(call), self.unit_expression(argument)),
                control,
            );
        }
        self.borrow_results.call_uses.push(BorrowCallUseFact {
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
        });
        Ok(())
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
