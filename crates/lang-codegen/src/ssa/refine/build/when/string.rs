//! String candidate operand borrowing and cleanup for `when` comparisons.
use lang_frontend::{ast::ExpressionId, source::Span};

use super::super::{Builder, Slot, field::OwnerRef};
use crate::ssa::{lowering_support::LoweringError, model::LoanKind};

impl Builder<'_, '_> {
    pub(super) fn string_when_name_candidate(
        &mut self,
        condition: ExpressionId,
        span: Span,
    ) -> Result<(Slot, Option<Slot>), LoweringError> {
        if let Some(loan) = self.borrowed_string_loan(condition)? {
            return Ok((loan, None));
        }
        let owner = self.owner_loan(OwnerRef::Expression(condition), LoanKind::Shared, span)?;
        Ok((owner.loan, owner.scoped.then_some(owner.loan)))
    }
}
