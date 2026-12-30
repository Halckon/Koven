//! `Array<T>.swap(i, j)` / `MutableList<T>.swap(i, j)` lowering in the refined CFG.

use lang_frontend::{ast::ExpressionId, ownership_checking::UnitDropPoint, source::Span};

use super::super::{Builder, IndexReceiver, Lowered};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    refine::body::ROp,
};

impl Builder<'_, '_> {
    pub(super) fn container_swap(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .container_swap(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let receiver = descriptor.receiver().expression();
        let Some(address) = self.receiver_address(receiver, span)? else {
            return Ok(Lowered::Diverged);
        };
        let Some(first_index) = self.lower_index_with_receiver(
            descriptor.first_index().expression(),
            &[],
            IndexReceiver::Other,
        )?
        else {
            return Ok(Lowered::Diverged);
        };
        let first_index =
            self.snapshot_binding_if_name(descriptor.first_index().expression(), first_index)?;
        let Some(second_index) = self.lower_index_with_receiver(
            descriptor.second_index().expression(),
            &[],
            IndexReceiver::Other,
        )?
        else {
            return Ok(Lowered::Diverged);
        };
        let mut mutated = None;
        let (owner, field_loans) = if let Some(address) = &address.0 {
            let loans =
                self.receiver_loans(address, crate::ssa::model::LoanKind::Exclusive, span)?;
            let leaf = loans
                .last()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
                .loan;
            (leaf, loans)
        } else if let Ok(symbol) = self.named_container_symbol(receiver, span) {
            let owner = if let Some(loan) = self.writable_loan(receiver, symbol)? {
                self.end_views_of(symbol, span)?;
                loan
            } else {
                let owner = self.mutation_owner(receiver, symbol, span)?;
                let slot = owner.slot;
                mutated = Some(owner);
                slot
            };
            (owner, Vec::new())
        } else if self.inputs.is_field_projection(receiver) {
            let loans = self.nested_owner_loans(receiver, span)?;
            let leaf = loans
                .last()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
                .loan;
            (leaf, loans)
        } else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let has_field_loans = !field_loans.is_empty();
        self.push(
            ROp::ContainerSwap {
                owner,
                first_index,
                second_index,
            },
            Vec::new(),
            span,
        )?;
        if let Some(owner) = mutated {
            self.finish_mutation(owner, span)?;
        }
        for loan in field_loans.into_iter().rev() {
            self.end_owner_loan(loan, span)?;
        }
        if has_field_loans {
            self.drops(UnitDropPoint::AfterExpression(descriptor.receiver()))?;
        }
        self.drops(UnitDropPoint::AfterExpression(descriptor.first_index()))?;
        self.drops(UnitDropPoint::AfterExpression(descriptor.second_index()))?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Unit)
    }
}
