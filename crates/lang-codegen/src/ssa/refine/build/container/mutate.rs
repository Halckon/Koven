//! `MutableList<T>` mutating operations (`clear`, `removeAt`, `removeFirst`,
//! `removeLast`, `insertAt`) for owned locals and `inout` parameter loans.
use lang_frontend::{ast::ExpressionId, ownership_checking::UnitDropPoint, source::Span};

use super::super::{Builder, IndexReceiver, Lowered};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, MutableListMutationKind},
    refine::body::ROp,
};

impl Builder<'_, '_> {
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
        let symbol = self.named_container_symbol(descriptor.receiver().expression(), span)?;
        if let Some(loan) = self.inout_loan(symbol) {
            self.end_views_of(symbol, span)?;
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
        } else {
            let binding = *self
                .bindings
                .get(&symbol)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            self.push(ROp::ContainerClear { owner: binding }, vec![binding], span)?;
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
        let symbol = self.named_container_symbol(descriptor.receiver().expression(), span)?;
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
        if let Some(loan) = self.inout_loan(symbol) {
            self.end_views_of(symbol, span)?;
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
        } else {
            let binding = *self
                .bindings
                .get(&symbol)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            self.push(
                ROp::ContainerRemoveAt {
                    owner: binding,
                    index,
                },
                vec![removed, binding],
                span,
            )?;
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
        let symbol = self.named_container_symbol(descriptor.receiver().expression(), span)?;
        let element_ty = self.ssa_type(self.c(descriptor.element_type()), span)?;
        let removed = self.body.slot(EntityType::Value(element_ty));
        if let Some(loan) = self.inout_loan(symbol) {
            self.end_views_of(symbol, span)?;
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
        } else {
            let binding = *self
                .bindings
                .get(&symbol)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            self.push(
                ROp::ContainerRemoveFirst { owner: binding },
                vec![removed, binding],
                span,
            )?;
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
        let symbol = self.named_container_symbol(descriptor.receiver().expression(), span)?;
        let element_ty = self.ssa_type(self.c(descriptor.element_type()), span)?;
        let removed = self.body.slot(EntityType::Value(element_ty));
        if let Some(loan) = self.inout_loan(symbol) {
            self.end_views_of(symbol, span)?;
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
        } else {
            let binding = *self
                .bindings
                .get(&symbol)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            self.push(
                ROp::ContainerRemoveLast { owner: binding },
                vec![removed, binding],
                span,
            )?;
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
        let symbol = self.named_container_symbol(descriptor.receiver().expression(), span)?;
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
        if let Some(loan) = self.inout_loan(symbol) {
            self.end_views_of(symbol, span)?;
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
        } else {
            let binding = *self
                .bindings
                .get(&symbol)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            self.push(
                ROp::ContainerInsertAt {
                    owner: binding,
                    index,
                    element,
                },
                vec![binding],
                span,
            )?;
        }
        self.drops(UnitDropPoint::AfterExpression(descriptor.index()))?;
        self.drops(UnitDropPoint::AfterExpression(descriptor.element()))?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Unit)
    }
}
