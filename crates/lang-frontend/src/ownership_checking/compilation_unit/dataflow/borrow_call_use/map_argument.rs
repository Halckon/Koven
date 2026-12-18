//! Admit an exact Map slot loan as the sole synchronous Borrow argument.
use super::{
    ActiveLoanOwner, BorrowCallUseFact, BorrowSourceLoan, Checker, DropPoint, ExpressionId,
    LoanKind, LoanTarget, StagedBorrowCallUse,
};
use crate::{
    name_resolution::SymbolKind,
    ownership_checking::{OwnershipBindingKind, UnitOwnershipPlace},
    parser::Expression,
    type_checking::{UnitMapRequireValueDescriptor, UnitTypeId},
};

impl Checker<'_> {
    pub(super) fn map_borrow_argument(
        &self,
        call: ExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
        map: UnitMapRequireValueDescriptor,
    ) -> bool {
        crate::ownership_checking::borrow_result::map_argument::shape(
            self.parsed.ast(),
            self.typed,
            self.unit_expression(call),
            self.unit_expression(argument),
            parameter,
            map,
        ) && self.map_borrow_root(map).is_some()
            && self
                .borrow_argument_admission_index()
                .allows_bounded_map_call(self.parsed, call)
    }

    fn map_borrow_root(&self, map: UnitMapRequireValueDescriptor) -> Option<UnitOwnershipPlace> {
        let receiver = map.receiver();
        if receiver.source_unit() != self.source_unit
            || !matches!(
                self.parsed
                    .ast()
                    .expressions()
                    .get(receiver.expression())
                    .ok()?
                    .payload(),
                Expression::Name
            )
        {
            return None;
        }
        let place = self.place(receiver.expression()).ok()??;
        let root = place.root();
        if !place.is_root() || root.source_unit() != self.source_unit {
            return None;
        }
        match self.symbol_kind(root)? {
            SymbolKind::Variable if self.is_move_only_variable(root) => Some(place),
            SymbolKind::ValueParameter
                if self.bindings.get(&root)?.kind() == OwnershipBindingKind::Shared =>
            {
                Some(place)
            }
            _ => None,
        }
    }

    pub(super) fn stage_map_borrow_argument(
        &self,
        call: ExpressionId,
        argument: ExpressionId,
        map: UnitMapRequireValueDescriptor,
        loan_start: usize,
        state: &mut super::super::State,
    ) -> Option<StagedBorrowCallUse> {
        let outer = self.unit_expression(call);
        let inner = map.expression();
        let argument = self.unit_expression(argument);
        if inner != argument {
            return None;
        }
        let place = self.map_borrow_root(map)?;
        if state.borrow_bindings.contains_key(&place.root())
            || state.non_owning.contains_key(&place.root())
            || state.immutable_captures.contains_key(&place.root())
        {
            return None;
        }
        let origin = LoanTarget::Place(place.clone());
        let mut rows = self
            .loans
            .get(loan_start..)?
            .iter()
            .filter(|row| row.call() == inner && row.argument() == map.receiver());
        let row = rows.next()?;
        if rows.next().is_some() || row.kind() != LoanKind::Shared || row.target() != &origin {
            return None;
        }
        // Do not fall back to an older receiver row, even if its span is equal.
        let mut live = state.loans.iter_mut().filter(|loan| {
            loan.owner == ActiveLoanOwner::Call(inner) && loan.origin == row.begin_span()
        });
        let loan = live.next()?;
        if live.next().is_some()
            || loan.kind != LoanKind::Shared
            || loan.reserved
            || loan.target != super::super::ActiveLoanTarget::Place(place)
        {
            return None;
        }
        loan.owner = ActiveLoanOwner::Call(outer);
        Some(StagedBorrowCallUse {
            use_fact: BorrowCallUseFact {
                expression: inner,
                call: outer,
                argument,
                source_loan: BorrowSourceLoan {
                    call: inner,
                    argument: map.receiver(),
                },
                origin,
                parent: None,
                end_point: DropPoint::CallReturn(outer),
            },
            early: None,
        })
    }
}
