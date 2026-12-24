//! 判空后的自有可空容器如何被改写：取出载荷、改写、放回原绑定，再重新取得判空视图。
use lang_frontend::{
    ast::ExpressionId, name_resolution::UnitSymbolId, parser::Expression, source::Span,
};

use super::super::Builder;
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind, SsaTypeId},
    refine::body::{RAbort, ROp, RTerm, Slot},
};

/// 改写期间持有的唯一 owner。`nullable` 只在接收者是判空后的可空绑定时存在。
pub(in crate::ssa::refine::build) struct MutationOwner {
    pub(in crate::ssa::refine::build) slot: Slot,
    nullable: Option<(UnitSymbolId, Slot, SsaTypeId)>,
}

impl Builder<'_, '_> {
    /// 取得 `receiver` 当前的唯一 owner。实参必须已经求值：判空视图在这里结束。
    pub(in crate::ssa::refine::build) fn mutation_owner(
        &mut self,
        receiver: ExpressionId,
        symbol: UnitSymbolId,
        span: Span,
    ) -> Result<MutationOwner, LoweringError> {
        let view = self.narrowed_view(receiver)?;
        let binding = *self
            .bindings
            .get(&symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let Some(proof) = view else {
            return Ok(MutationOwner {
                slot: binding,
                nullable: None,
            });
        };
        let EntityType::Loan { target: inner, .. } = self.body.slots[proof.0] else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        self.end_views_of_except(symbol, proof, span)?;
        let slot = self.value(
            ROp::NullableTake {
                owner: binding,
                proof,
            },
            EntityType::Value(inner),
            span,
        )?;
        self.consume_views_of(symbol);
        Ok(MutationOwner {
            slot,
            nullable: Some((symbol, binding, inner)),
        })
    }

    /// 改写完成：把载荷放回可空绑定，并让后续读取重新借用它。
    pub(in crate::ssa::refine::build) fn finish_mutation(
        &mut self,
        owner: MutationOwner,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some((symbol, binding, inner)) = owner.nullable else {
            return Ok(());
        };
        let EntityType::Value(nullable) = self.body.slots[binding.0] else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        self.push(
            ROp::NullableWrap {
                nullable,
                owner: owner.slot,
            },
            vec![binding],
            span,
        )?;
        self.reprove_owner(symbol, binding, inner, span)?;
        Ok(())
    }

    /// `expression` 原地改写的容器接收者（成员调用、元素赋值或 `Map` 写入）。
    pub(in crate::ssa::refine::build) fn mutated_container(
        &self,
        expression: ExpressionId,
        payload: &Expression,
    ) -> Option<ExpressionId> {
        let typed = self.inputs.typed;
        let id = self.unit(expression);
        let receiver = if let Expression::Assignment { target, .. } = payload {
            let target = self.unit(self.ungrouped_expr(*target).ok()?);
            typed.element_place(target).map(|place| place.receiver())
        } else {
            typed
                .container_append(id)
                .map(|call| call.receiver())
                .or_else(|| typed.container_clear(id).map(|call| call.receiver()))
                .or_else(|| typed.container_remove_at(id).map(|call| call.receiver()))
                .or_else(|| typed.container_remove_first(id).map(|call| call.receiver()))
                .or_else(|| typed.container_remove_last(id).map(|call| call.receiver()))
                .or_else(|| typed.container_insert_at(id).map(|call| call.receiver()))
                .or_else(|| typed.container_swap(id).map(|call| call.receiver()))
                .or_else(|| typed.map_put(id).map(|call| call.receiver()))
                .or_else(|| typed.map_remove(id).map(|call| call.receiver()))
        };
        receiver.map(|receiver| receiver.expression())
    }

    /// 前端已证明 `symbol` 非空，但旧视图因改写或汇合而结束：重新取得一个。
    /// 空值边只在前端证明有误时可达，选择中止而不是读取空载荷。
    pub(in crate::ssa::refine::build) fn reprove_owner(
        &mut self,
        symbol: UnitSymbolId,
        owner: Slot,
        inner: SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let view = self.body.slot(EntityType::Loan {
            kind: LoanKind::Shared,
            target: inner,
        });
        let absent = self.body.block();
        let present = self.body.block();
        self.body.blocks[present.0].view = Some(view);
        self.terminate(
            RTerm::NullBranch {
                owner,
                when_null: absent,
                when_non_null: present,
            },
            span,
        )?;
        self.block = Some(absent);
        self.terminate(RTerm::Abort(RAbort::NullAssertion), span)?;
        self.block = Some(present);
        let proof = self.guard_view(symbol, view, present, None);
        self.active_views.push(proof);
        Ok(view)
    }
}
