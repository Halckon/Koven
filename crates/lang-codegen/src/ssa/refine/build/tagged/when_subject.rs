//! Project active enum cases from the exact declared owner or shared loan.
use super::*;

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn borrowed_enum_loan(
        &self,
        root_ty: UnitTypeId,
        symbol: UnitSymbolId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let loan = if self
            .inputs
            .borrowed_enum_this(root_ty)
            .is_some_and(|(_, receiver)| receiver == symbol)
        {
            self.receiver
        } else {
            self.borrowed.get(&symbol).copied()
        }
        .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let target = self.ssa_type(root_ty, span)?;
        if !matches!(
            self.body.slots[loan.0],
            EntityType::Loan {
                kind: LoanKind::Shared | LoanKind::Exclusive,
                target: actual,
            } if actual == target
        ) {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        Ok(loan)
    }

    pub(in crate::ssa::refine::build) fn select_borrowed_case(
        &mut self,
        case: crate::ssa::refine::borrowed_box::Case,
        loan: Slot,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let (_, variant, payload) = self.variant(case.root, case.case, span)?;
        self.value(
            ROp::TaggedPayloadPlace {
                owner: loan,
                variant,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: payload,
            },
            span,
        )
    }

    pub(in crate::ssa::refine::build) fn when_enum_root(
        &self,
        subject: ExpressionId,
    ) -> Result<Option<UnitTypeId>, LoweringError> {
        let ty = self.expression_type(subject)?;
        Ok(self
            .inputs
            .owned_active_enum_when_subject(subject)
            .map(|(root, _)| root)
            .or_else(|| self.is_enum(ty).then_some(ty)))
    }

    /// Reuse the exact live binding, never a synthesized case value or owner.
    pub(in crate::ssa::refine::build) fn ensure_named_case_when_owner(
        &self,
        expression: ExpressionId,
        owner: Slot,
    ) -> Result<(), LoweringError> {
        if let Some((root, symbol)) = self.inputs.owned_active_enum_when_subject(expression) {
            let span = self.span(expression);
            if self.dead.contains(&symbol)
                || self.bindings.get(&symbol) != Some(&owner)
                || self.body.slots.get(owner.0)
                    != Some(&EntityType::Value(self.ssa_type(root, span)?))
            {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
        }
        Ok(())
    }

    pub(in crate::ssa::refine::build) fn required_when_value(
        &mut self,
        expression: ExpressionId,
    ) -> Result<Option<Slot>, LoweringError> {
        let value = self.required(expression)?;
        if let Some(owner) = value {
            self.ensure_named_case_when_owner(expression, owner)?;
        }
        Ok(value)
    }
}
