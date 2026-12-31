//! `MutableList<T>` mutating operations (`clear`, `removeAt`, `removeFirst`,
//! `removeLast`, `insertAt`) for owned locals, `inout` parameter loans, and
//! mutable field projection receivers.
use lang_frontend::{
    ast::ExpressionId, ownership_checking::UnitDropPoint, source::Span,
    type_checking::UnitExpressionId,
};

use super::super::{
    Builder, IndexReceiver, Lowered,
    element_field::{ReceiverAddress, TakenElement},
};
use super::narrowed_owner::MutationOwner;
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, MutableListMutationKind},
    refine::body::{ROp, Slot},
};

/// `MutableList` 与 `MutableMap` 的改写目标。
pub(in crate::ssa::refine::build) enum MutateTarget {
    Owned(OwnedTarget),
    Inout {
        loan: Slot,
        field_loans: Vec<super::super::field::OwnerLoan>,
    },
}

/// 改写期间由当前路径独占的容器值，改写后放回原处。
pub(in crate::ssa::refine::build) struct OwnedTarget {
    pub(in crate::ssa::refine::build) slot: Slot,
    home: OwnedHome,
}

enum OwnedHome {
    Binding(MutationOwner),
    Element(TakenElement),
    Field(Vec<super::super::field::OwnerLoan>, UnitExpressionId),
}

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn finish_owned_target(
        &mut self,
        target: OwnedTarget,
        span: Span,
    ) -> Result<(), LoweringError> {
        match target.home {
            OwnedHome::Binding(owner) => self.finish_mutation(owner, span),
            OwnedHome::Element(element) => self.restore_element(element, target.slot, span),
            OwnedHome::Field(loans, receiver) => {
                self.finish_mutate_field_loans(loans, receiver, span)
            }
        }
    }

    pub(in crate::ssa::refine::build) fn mutate_target(
        &mut self,
        receiver: UnitExpressionId,
        address: &ReceiverAddress,
        span: Span,
    ) -> Result<MutateTarget, LoweringError> {
        let expr = receiver.expression();
        if let Some(address) = &address.0 {
            if address.0.ends_at_element() {
                let (slot, element) = self.take_element(address, span)?;
                return Ok(MutateTarget::Owned(OwnedTarget {
                    slot,
                    home: OwnedHome::Element(element),
                }));
            }
            let field_loans = self.receiver_container(address, span)?;
            return self.field_mutate_target(field_loans, receiver, span);
        }
        if let Ok(symbol) = self.named_container_symbol(expr, span) {
            if let Some(loan) = self.writable_loan(expr, symbol)? {
                self.end_views_of(symbol, span)?;
                Ok(MutateTarget::Inout {
                    loan,
                    field_loans: Vec::new(),
                })
            } else {
                let owner = self.mutation_owner(expr, symbol, span)?;
                Ok(MutateTarget::Owned(OwnedTarget {
                    slot: owner.slot,
                    home: OwnedHome::Binding(owner),
                }))
            }
        } else if self.inputs.is_field_projection(expr) {
            let field_loans = self.nested_owner_loans(expr, span)?;
            self.field_mutate_target(field_loans, receiver, span)
        } else {
            Err(error(LoweringErrorKind::MissingFact, span))
        }
    }

    /// 字段容器：通常经独占借用改写；值类之内取出的容器由当前路径拥有，直接改写其值（SPEC-1575）。
    fn field_mutate_target(
        &self,
        field_loans: Vec<super::super::field::OwnerLoan>,
        receiver: UnitExpressionId,
        span: Span,
    ) -> Result<MutateTarget, LoweringError> {
        let slot = field_loans
            .last()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
            .loan;
        Ok(match self.body.slots[slot.0] {
            EntityType::Value(_) => MutateTarget::Owned(OwnedTarget {
                slot,
                home: OwnedHome::Field(field_loans, receiver),
            }),
            _ => MutateTarget::Inout {
                loan: slot,
                field_loans,
            },
        })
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
        let Some(address) = self.receiver_address(descriptor.receiver().expression(), span)? else {
            return Ok(Lowered::Diverged);
        };
        match self.mutate_target(descriptor.receiver(), &address, span)? {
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
                self.finish_owned_target(owner, span)?;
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
        let Some(address) = self.receiver_address(descriptor.receiver().expression(), span)? else {
            return Ok(Lowered::Diverged);
        };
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
        match self.mutate_target(descriptor.receiver(), &address, span)? {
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
                self.finish_owned_target(owner, span)?;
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
        let Some(address) = self.receiver_address(descriptor.receiver().expression(), span)? else {
            return Ok(Lowered::Diverged);
        };
        let element_ty = self.ssa_type(self.c(descriptor.element_type()), span)?;
        let removed = self.body.slot(EntityType::Value(element_ty));
        match self.mutate_target(descriptor.receiver(), &address, span)? {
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
                self.finish_owned_target(owner, span)?;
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
        let Some(address) = self.receiver_address(descriptor.receiver().expression(), span)? else {
            return Ok(Lowered::Diverged);
        };
        let element_ty = self.ssa_type(self.c(descriptor.element_type()), span)?;
        let removed = self.body.slot(EntityType::Value(element_ty));
        match self.mutate_target(descriptor.receiver(), &address, span)? {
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
                self.finish_owned_target(owner, span)?;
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
        let Some(address) = self.receiver_address(descriptor.receiver().expression(), span)? else {
            return Ok(Lowered::Diverged);
        };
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
        match self.mutate_target(descriptor.receiver(), &address, span)? {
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
                self.finish_owned_target(owner, span)?;
            }
        }
        self.drops(UnitDropPoint::AfterExpression(descriptor.index()))?;
        self.drops(UnitDropPoint::AfterExpression(descriptor.element()))?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Unit)
    }
}
