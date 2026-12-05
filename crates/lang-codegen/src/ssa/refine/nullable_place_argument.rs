//! Borrow a named owner through an ABI-compatible nullable handle.
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::{
        LoanKind, OwnershipBindingKind, UnitCallArgumentOwnershipKind, UnitDropPoint,
        UnitLoanTarget,
    },
    type_checking::{
        CallableResultSource, ExpressionCategory, NominalKind, UnitCallTarget, UnitExpressionId,
        UnitTypeId, UnitTypeKind,
    },
};

use super::RefineInputs;

impl RefineInputs<'_> {
    pub(super) fn string_borrow_adaptation(
        &self,
        argument: UnitExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        let Some(UnitTypeKind::Nullable(inner)) = self.typed.types().get(parameter) else {
            return false;
        };
        matches!(
            self.typed.types().get(*inner),
            Some(UnitTypeKind::Builtin(
                lang_frontend::type_checking::BuiltinType::String
            ))
        ) && self
            .typed
            .expression_type(argument)
            .and_then(|ty| self.concrete(ty))
            == Some(*inner)
    }

    /// The selected call lends either the named root or a borrow binding's proven origin.
    pub(super) fn string_nullable_place_borrow(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        symbol: UnitSymbolId,
        parameter: UnitTypeId,
    ) -> bool {
        self.string_borrow_adaptation(argument, parameter)
            && self.typed.expression_category(argument) == Some(ExpressionCategory::Place)
            && self.owned.loans().iter().any(|loan| {
                loan.call() == call
                    && loan.argument() == argument
                    && loan.kind() == LoanKind::Shared
                    && (matches!(loan.target(), UnitLoanTarget::Place(place)
                        if place.is_root() && place.root() == symbol)
                        || self
                            .owned
                            .borrow_results()
                            .bindings()
                            .iter()
                            .any(|binding| {
                                binding.binding() == symbol && binding.origin() == loan.target()
                            }))
            })
    }

    pub(super) fn nullable_class_argument_inner(
        &self,
        argument: UnitExpressionId,
        parameter: UnitTypeId,
    ) -> Option<UnitTypeId> {
        let UnitTypeKind::Nullable(inner) = self.typed.types().get(parameter)? else {
            return None;
        };
        if self.concrete(self.typed.expression_type(argument)?)? != *inner {
            return None;
        }
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = self.typed.types().get(*inner)?
        else {
            return None;
        };
        let nominal = self
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?;
        (nominal.kind() == NominalKind::Class && arguments.is_empty()).then_some(*inner)
    }

    /// Admit the exact source loan and its ordinary call-return cleanup before lending its slot.
    pub(super) fn class_nullable_place_borrow(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        symbol: UnitSymbolId,
        parameter: UnitTypeId,
    ) -> bool {
        let Some(inner) = self.nullable_class_argument_inner(argument, parameter) else {
            return false;
        };
        if self
            .typed
            .symbol_type(symbol)
            .and_then(|ty| self.concrete(ty))
            != Some(inner)
            || !(self.owned.binding_kind(symbol) == Some(OwnershipBindingKind::Owned)
                || self
                    .owned
                    .formed_owned_locals()
                    .binary_search(&symbol)
                    .is_ok())
            || self.typed.expression_category(argument) != Some(ExpressionCategory::Place)
            || self.owned.call_may_dispatch(call) != Some(true)
            || !self.owned.call_argument_completed(argument)
            || !self.typed.call(call).is_some_and(|site| {
                matches!(site.target(), UnitCallTarget::Declaration(_))
                    && site.receiver().is_none()
                    && site.result_source() == CallableResultSource::Owned
                    && site.arguments().len() == 1
            })
        {
            return false;
        }
        let contracts = self.owned.call_argument_contracts();
        let matches_contract =
            |contract: &lang_frontend::ownership_checking::UnitCallArgumentOwnershipContract| {
                contract.argument() == argument
                    && contract.parameter_index() == 0
                    && self.concrete(contract.parameter_type()) == Some(parameter)
                    && contract.category() == ExpressionCategory::Place
                    && contract.kind() == UnitCallArgumentOwnershipKind::SharedLoan
                    && !contract.crosses_thread()
            };
        if !match self.drop_index {
            Some(index) => {
                matches!(index.argument_contract_rows(call, contracts), [row] if matches_contract(&contracts[*row]))
            }
            None => {
                let mut rows = contracts.iter().filter(|contract| contract.call() == call);
                rows.next().is_some_and(matches_contract) && rows.next().is_none()
            }
        } {
            return false;
        }
        let loans = self.owned.loans();
        let loan = match self.drop_index {
            Some(index) => index.exact_call_loan(call, argument, loans),
            None => {
                let mut candidates = loans
                    .iter()
                    .filter(|loan| loan.call() == call && loan.argument() == argument);
                candidates.next().filter(|_| candidates.next().is_none())
            }
        };
        let Some(loan) = loan.filter(|loan| loan.kind() == LoanKind::Shared
            && matches!(loan.target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == symbol)) else {
            return false;
        };
        let ends = self.owned.direct_call_loan_ends();
        let point = UnitDropPoint::CallReturn(call);
        let matches_end = |end: &lang_frontend::ownership_checking::UnitDirectCallLoanEndFact| {
            end.loan() == loan && end.preceding_drops() == 0 && end.preceding_call_loan_ends() == 0
        };
        match self.drop_index {
            Some(index) => {
                matches!(index.direct_call_end_rows(point, ends), [row] if matches_end(&ends[*row]))
            }
            None => {
                let mut rows = ends.iter().filter(|end| end.point() == point);
                rows.next().is_some_and(matches_end) && rows.next().is_none()
            }
        }
    }
}
