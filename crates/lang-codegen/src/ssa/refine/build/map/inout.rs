//! `MutableMap<K, V>` `.put(k, v)` and `.remove(k)` lowering (owned and `inout` loans).
use lang_frontend::{ast::ExpressionId, ownership_checking::UnitDropPoint, source::Span};

use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::EntityType,
    refine::{
        body::{ROp, Slot},
        build::{Builder, Lowered},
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
        let receiver = descriptor.receiver().expression();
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
        // The receiver is a stable place. Activate the exclusive loan only after both
        // arguments have completed, then restore the parent before its last-use drops.
        if self.inputs.is_field_projection(receiver) {
            let chain = self.nested_owner_loans(receiver, span)?;
            let loan = chain
                .last()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
                .loan;
            self.push(
                ROp::MapPutInout {
                    loan,
                    key,
                    value: val,
                },
                Vec::new(),
                span,
            )?;
            for owner in chain.into_iter().rev() {
                self.end_owner_loan(owner, span)?;
            }
            self.drops(UnitDropPoint::AfterExpression(descriptor.receiver()))?;
        } else {
            let symbol = self.named_container_symbol(receiver, span)?;
            if let Some(loan) = self.inout_loan(symbol) {
                self.end_views_of(symbol, span)?;
                self.push(
                    ROp::MapPutInout {
                        loan,
                        key,
                        value: val,
                    },
                    Vec::new(),
                    span,
                )?;
            } else {
                let owner = self.mutation_owner(receiver, symbol, span)?;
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
                self.finish_mutation(owner, span)?;
            }
        }
        self.drops(UnitDropPoint::AfterExpression(descriptor.value()))?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Unit)
    }

    pub(super) fn map_remove_inout(
        &mut self,
        expression: ExpressionId,
        loan: Slot,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .map_remove(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let symbol = self.named_container_symbol(descriptor.receiver().expression(), span)?;
        let key_expr = descriptor.key().expression();
        let key_loans = self.pending_call_loans.len();
        let Some(key) = self.map_query_key(key_expr, descriptor.key_type())? else {
            return Ok(Lowered::Diverged);
        };
        self.end_views_of(symbol, span)?;
        let result_ty = self.ssa_type(self.expression_type(expression)?, span)?;
        let removed = self.body.slot(EntityType::Value(result_ty));
        self.push(ROp::MapRemoveInout { loan, key }, vec![removed], span)?;
        self.end_query_key_loans(key_loans, span)?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Lowered::Value(removed))
    }
}
