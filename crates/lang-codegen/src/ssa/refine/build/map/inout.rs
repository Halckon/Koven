//! `MutableMap<K, V>` `.put(k, v)` / `m[k] = v` and `.remove(k)` lowering for owned bindings,
//! `inout` loans and mutable field projections.
use lang_frontend::{ast::ExpressionId, ownership_checking::UnitDropPoint, source::Span};

use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::EntityType,
    refine::{
        body::ROp,
        build::{Builder, Lowered, container::mutate::MutateTarget},
    },
};

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn map_put(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .map_put(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let Some(address) = self.receiver_address(descriptor.receiver().expression(), span)? else {
            return Ok(Lowered::Diverged);
        };
        let key_expr = descriptor.key().expression();
        let Some(key) = self.required_element(key_expr)? else {
            return Ok(Lowered::Diverged);
        };
        let key = self.snapshot_binding_if_name(key_expr, key)?;
        let value_expr = descriptor.value().expression();
        let Some(val) = self.required(value_expr)? else {
            return Ok(Lowered::Diverged);
        };
        let value_ty = self.c(descriptor.value_type());
        // 值求值可能提前离开；键到此时才装入可空层，此前仍由原所有者清理。
        let key = self.adapt(key, key_expr, self.c(descriptor.key_type()))?;
        let val = self.adapt(val, value_expr, value_ty)?;
        if self.move_only(self.c(descriptor.key_type())) {
            self.deliver(key_expr);
        }
        if self.move_only(value_ty) {
            self.deliver(value_expr);
        }
        match self.mutate_target(descriptor.receiver(), &address, span)? {
            MutateTarget::Inout { loan, field_loans } => {
                self.push(
                    ROp::MapPutInout {
                        loan,
                        key,
                        value: val,
                    },
                    Vec::new(),
                    span,
                )?;
                self.finish_mutate_field_loans(field_loans, descriptor.receiver(), span)?;
            }
            MutateTarget::Owned(owner) => {
                let binding = owner.slot;
                self.push(
                    ROp::MapPut {
                        owner: binding,
                        key,
                        value: val,
                    },
                    vec![binding],
                    span,
                )?;
                self.finish_owned_target(owner, span)?;
            }
        }
        self.drops(UnitDropPoint::AfterExpression(descriptor.value()))?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Unit)
    }

    pub(super) fn map_remove(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .map_remove(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let Some(address) = self.receiver_address(descriptor.receiver().expression(), span)? else {
            return Ok(Lowered::Diverged);
        };
        let key_expr = descriptor.key().expression();
        let key_loans = self.pending_call_loans.len();
        let map_expr = descriptor.receiver().expression();
        // 兄弟字段作键时等接收者独占父对象之后再从中借出；若有下标则先求值。
        let (early_key, sibling_indices) =
            if self.sibling_field_key(key_expr, descriptor.key_type(), map_expr) {
                let Some(indices) = self.sibling_key_indices(key_expr)? else {
                    return Ok(Lowered::Diverged);
                };
                (None, indices)
            } else {
                let Some(key) = self.map_query_key(key_expr, descriptor.key_type())? else {
                    return Ok(Lowered::Diverged);
                };
                (Some(key), Vec::new())
            };
        let result_ty = self.ssa_type(self.expression_type(expression)?, span)?;
        let removed = self.body.slot(EntityType::Value(result_ty));
        match self.mutate_target(descriptor.receiver(), &address, span)? {
            MutateTarget::Inout { loan, field_loans } => {
                let key = match early_key {
                    Some(key) => key,
                    None => self.sibling_key_loan(
                        key_expr,
                        map_expr,
                        &field_loans,
                        &sibling_indices,
                    )?,
                };
                self.push(ROp::MapRemoveInout { loan, key }, vec![removed], span)?;
                self.end_query_key_loans(key_loans, span)?;
                self.finish_mutate_field_loans(field_loans, descriptor.receiver(), span)?;
            }
            MutateTarget::Owned(owner) => {
                let key = early_key.ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
                let binding = owner.slot;
                self.push(
                    ROp::MapRemove {
                        owner: binding,
                        key,
                    },
                    vec![binding, removed],
                    span,
                )?;
                self.end_query_key_loans(key_loans, span)?;
                self.finish_owned_target(owner, span)?;
            }
        }
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(removed))
    }
}
