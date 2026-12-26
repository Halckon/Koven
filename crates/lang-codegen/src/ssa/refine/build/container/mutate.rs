//! `MutableList<T>` mutating operations (`clear`, `removeAt`, `removeFirst`,
//! `removeLast`, `insertAt`) for owned locals, `inout` parameter loans, and
//! mutable field projection receivers.
use lang_frontend::{
    ast::ExpressionId, ownership_checking::UnitDropPoint, source::Span,
    type_checking::UnitExpressionId,
};

use super::super::{Builder, IndexReceiver, Lowered};
use super::narrowed_owner::MutationOwner;
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, MutableListMutationKind},
    refine::body::{ROp, Slot},
};

/// `MutableList` 与 `MutableMap` 的改写目标。
pub(in crate::ssa::refine::build) enum MutateTarget {
    Owned(MutationOwner),
    Inout {
        loan: Slot,
        field_loans: Vec<super::super::field::OwnerLoan>,
    },
}

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn mutate_target(
        &mut self,
        receiver: UnitExpressionId,
        span: Span,
    ) -> Result<MutateTarget, LoweringError> {
        let expr = receiver.expression();
        if let Ok(symbol) = self.named_container_symbol(expr, span) {
            if let Some(loan) = self.inout_loan(symbol) {
                self.end_views_of(symbol, span)?;
                Ok(MutateTarget::Inout {
                    loan,
                    field_loans: Vec::new(),
                })
            } else {
                Ok(MutateTarget::Owned(
                    self.mutation_owner(expr, symbol, span)?,
                ))
            }
        } else if self.inputs.is_field_projection(expr) {
            let field_loans = self.nested_owner_loans(expr, span)?;
            let loan = field_loans
                .last()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
                .loan;
            Ok(MutateTarget::Inout { loan, field_loans })
        } else {
            Err(error(LoweringErrorKind::MissingFact, span))
        }
    }

    pub(in crate::ssa::refine::build) fn finish_mutate_field_loans(
        &mut self,
        field_loans: Vec<super::super::field::OwnerLoan>,
        receiver: UnitExpressionId,
        span: Span,
    ) -> Result<(), LoweringError> {
        if field_loans.is_empty() {
            return Ok(());
        }
        for loan in field_loans.into_iter().rev() {
            self.end_owner_loan(loan, span)?;
        }
        self.drops(UnitDropPoint::AfterExpression(receiver))
    }

    pub(super) fn container_clear(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .container_clear(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        match self.mutate_target(descriptor.receiver(), span)? {
            MutateTarget::Inout { loan, field_loans } => {
                self.push(
                    ROp::ContainerMutateInout {
                        loan,
                        kind: MutableListMutationKind::Clear,
                        index: None,
                        element: None,
                    },
                    Vec::new(),
                    span,
                )?;
                self.finish_mutate_field_loans(field_loans, descriptor.receiver(), span)?;
            }
            MutateTarget::Owned(owner) => {
                let binding = owner.slot;
                self.push(ROp::ContainerClear { owner: binding }, vec![binding], span)?;
                self.finish_mutation(owner, span)?;
            }
        }
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Unit)
    }

    pub(super) fn container_remove_at(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .container_remove_at(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let Some(index) = self.lower_index_with_receiver(
            descriptor.index().expression(),
            &[],
            IndexReceiver::Other,
        )?
        else {
            return Ok(Lowered::Diverged);
        };
        let element_ty = self.ssa_type(self.c(descriptor.element_type()), span)?;
        let removed = self.body.slot(EntityType::Value(element_ty));
        match self.mutate_target(descriptor.receiver(), span)? {
            MutateTarget::Inout { loan, field_loans } => {
                self.push(
                    ROp::ContainerMutateInout {
                        loan,
                        kind: MutableListMutationKind::RemoveAt,
                        index: Some(index),
                        element: None,
                    },
                    vec![removed],
                    span,
                )?;
                self.finish_mutate_field_loans(field_loans, descriptor.receiver(), span)?;
            }
            MutateTarget::Owned(owner) => {
                let binding = owner.slot;
                self.push(
                    ROp::ContainerRemoveAt {
                        owner: binding,
                        index,
                    },
                    vec![removed, binding],
                    span,
                )?;
                self.finish_mutation(owner, span)?;
            }
        }
        self.drops(UnitDropPoint::AfterExpression(descriptor.index()))?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(removed))
    }

    pub(super) fn container_remove_first(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .container_remove_first(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let element_ty = self.ssa_type(self.c(descriptor.element_type()), span)?;
        let removed = self.body.slot(EntityType::Value(element_ty));
        match self.mutate_target(descriptor.receiver(), span)? {
            MutateTarget::Inout { loan, field_loans } => {
                self.push(
                    ROp::ContainerMutateInout {
                        loan,
                        kind: MutableListMutationKind::RemoveFirst,
                        index: None,
                        element: None,
                    },
                    vec![removed],
                    span,
                )?;
                self.finish_mutate_field_loans(field_loans, descriptor.receiver(), span)?;
            }
            MutateTarget::Owned(owner) => {
                let binding = owner.slot;
                self.push(
                    ROp::ContainerRemoveFirst { owner: binding },
                    vec![removed, binding],
                    span,
                )?;
                self.finish_mutation(owner, span)?;
            }
        }
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(removed))
    }

    pub(super) fn container_remove_last(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .container_remove_last(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let element_ty = self.ssa_type(self.c(descriptor.element_type()), span)?;
        let removed = self.body.slot(EntityType::Value(element_ty));
        match self.mutate_target(descriptor.receiver(), span)? {
            MutateTarget::Inout { loan, field_loans } => {
                self.push(
                    ROp::ContainerMutateInout {
                        loan,
                        kind: MutableListMutationKind::RemoveLast,
                        index: None,
                        element: None,
                    },
                    vec![removed],
                    span,
                )?;
                self.finish_mutate_field_loans(field_loans, descriptor.receiver(), span)?;
            }
            MutateTarget::Owned(owner) => {
                let binding = owner.slot;
                self.push(
                    ROp::ContainerRemoveLast { owner: binding },
                    vec![removed, binding],
                    span,
                )?;
                self.finish_mutation(owner, span)?;
            }
        }
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(removed))
    }

    pub(super) fn container_insert_at(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .container_insert_at(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let index_expr = descriptor.index().expression();
        let Some(index) = self.lower_index_with_receiver(index_expr, &[], IndexReceiver::Other)?
        else {
            return Ok(Lowered::Diverged);
        };
        let index = self.snapshot_binding_if_name(index_expr, index)?;
        let element_expr = descriptor.element().expression();
        let Some(element) = self.required_element(element_expr)? else {
            return Ok(Lowered::Diverged);
        };
        let element = self.adapt(element, element_expr, self.c(descriptor.element_type()))?;
        self.deliver(element_expr);
        match self.mutate_target(descriptor.receiver(), span)? {
            MutateTarget::Inout { loan, field_loans } => {
                self.push(
                    ROp::ContainerMutateInout {
                        loan,
                        kind: MutableListMutationKind::InsertAt,
                        index: Some(index),
                        element: Some(element),
                    },
                    Vec::new(),
                    span,
                )?;
                self.finish_mutate_field_loans(field_loans, descriptor.receiver(), span)?;
            }
            MutateTarget::Owned(owner) => {
                let binding = owner.slot;
                self.push(
                    ROp::ContainerInsertAt {
                        owner: binding,
                        index,
                        element,
                    },
                    vec![binding],
                    span,
                )?;
                self.finish_mutation(owner, span)?;
            }
        }
        self.drops(UnitDropPoint::AfterExpression(descriptor.index()))?;
        self.drops(UnitDropPoint::AfterExpression(descriptor.element()))?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Unit)
    }
}
