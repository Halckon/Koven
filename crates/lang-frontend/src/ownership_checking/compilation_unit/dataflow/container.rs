//! Source-qualified intrinsic sequential-container element expression dataflow。

use crate::{
    diagnostic::{Diagnostic, Severity},
    ownership_checking::LoanKind,
    type_checking::{Copyability, UnitElementPlaceDescriptor},
};

use super::{
    AccessKind, ActiveLoan, ActiveLoanOwner, ActiveLoanTarget, Checker, ExpressionUse, Flows,
    OwnershipCheckingError, State, add_parameter_label,
};

impl Checker<'_> {
    /// Evaluate only the address: receiver as a place, then the index as a
    /// read on its normal edge. Callers still must check the requested
    /// access separately, and cannot use an error or abnormal edge as proof.
    pub(super) fn evaluate_element_address(
        &mut self,
        address: UnitElementPlaceDescriptor,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let receiver = address.receiver().expression();
        let before = self.diagnostics.len();
        let mut flows = self.check_expression(
            receiver,
            state,
            ExpressionUse::Place {
                parameter_span: None,
            },
        )?;
        let index = address.index().expression();
        // receiver 本身是元素时，它的 place 先于内层下标形成（Guide 12），求值期间须保持有效。
        // 只读求值不发布 loan 事实：后端按同一顺序自行借用外层元素。
        if self.diagnostics.len() != before || !self.is_element_read(receiver)? {
            return self.chain_expression(flows, index, ExpressionUse::Read);
        }
        let owner = ActiveLoanOwner::ElementAddress(self.unit_expression(receiver));
        if let Some(next) = flows.next.as_mut()
            && let Some(place) = self.element_read_place(receiver)?
        {
            let place = self.canonical_borrow_place(&place, next);
            next.loans.push(ActiveLoan {
                owner,
                target: ActiveLoanTarget::Place(place),
                kind: LoanKind::Shared,
                reserved: false,
                origin: self.parsed.ast().expressions().get(receiver)?.span(),
            });
        }
        let mut flows = self.chain_expression(flows, index, ExpressionUse::Read)?;
        for edge in flows.states_mut() {
            edge.loans.retain(|loan| loan.owner != owner);
        }
        Ok(flows)
    }

    pub(super) fn check_element_expression(
        &mut self,
        expression: crate::ast::ExpressionId,
        state: State,
        usage: ExpressionUse,
    ) -> Result<Flows, OwnershipCheckingError> {
        let Some(descriptor) = self.qualified_element_address(expression)? else {
            return Ok(Flows::next(state));
        };
        let diagnostic_count = self.diagnostics.len();
        let mut flows = self.evaluate_element_address(descriptor, state)?;
        let Some(state) = flows.next.as_mut() else {
            return Ok(flows);
        };
        if self.diagnostics.len() != diagnostic_count
            || matches!(usage, ExpressionUse::Place { .. })
        {
            return Ok(flows);
        }

        if self
            .typed
            .is_diagnostic_error_type(descriptor.element_type())
        {
            return Ok(flows);
        }
        let move_only = match self.typed.copyability(descriptor.element_type()) {
            Copyability::Copyable => false,
            Copyability::MoveOnly => true,
            Copyability::Error
                if self
                    .typed
                    .copyability_error_is_diagnostic(descriptor.element_type()) =>
            {
                return Ok(flows);
            }
            Copyability::Unknown | Copyability::Error => {
                return Err(OwnershipCheckingError::InvalidUnitArgumentType {
                    source_unit: self.source_unit.index(),
                    expression: expression.index(),
                });
            }
        };
        let parameter_span = match usage {
            ExpressionUse::Consume { parameter_span } => parameter_span,
            ExpressionUse::Read | ExpressionUse::Place { .. } => None,
        };
        let primary = self.parsed.ast().expressions().get(expression)?.span();
        let place = self.place(expression)?;
        if let Some(place) = &place {
            let access = if matches!(usage, ExpressionUse::Consume { .. }) && move_only {
                AccessKind::Move
            } else {
                AccessKind::Read
            };
            if !self.access_place(place, access, primary, parameter_span, state)? {
                return Ok(flows);
            }
        }
        if !move_only {
            return Ok(flows);
        }

        let mut diagnostic = Diagnostic::new(
            self.sources,
            Severity::Error,
            self.codes.container_element_move,
            "cannot move a non-Copyable element out of a sequential container",
            primary,
        )?;
        if let Some(place) = place {
            diagnostic.add_label(
                self.sources,
                self.symbol_span(place.root())?,
                "container owner remains responsible for every initialized element",
            )?;
        } else if let Some(owner) = self.temporary_element_owner(expression)? {
            diagnostic.add_label(
                self.sources,
                self.parsed
                    .ast()
                    .expressions()
                    .get(owner.expression())?
                    .span(),
                "temporary container owns every initialized element",
            )?;
        }
        add_parameter_label(self.sources, &mut diagnostic, parameter_span)?;
        self.diagnostics.push(diagnostic);
        Ok(flows)
    }
}
