//! 判空后的自有可空容器或对象如何被改写：取出载荷、改写、放回原绑定，再重新取得判空视图。
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    parser::Expression,
    source::Span,
    type_checking::{ParameterMode, UnitAggregateProjectionReceiver, UnitCallReceiverOrigin},
};

use super::super::Builder;
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind, SsaTypeId, SsaTypeKind},
    refine::body::{BlockRef, RAbort, ROp, RTerm, Slot},
};

/// 改写期间持有的唯一 owner。`nullable` 只在接收者是判空后的可空绑定时存在。
#[derive(Clone, Copy, Debug)]
pub(in crate::ssa::refine::build) struct MutationOwner {
    pub(in crate::ssa::refine::build) slot: Slot,
    pub(in crate::ssa::refine::build) nullable: Option<(UnitSymbolId, Slot, SsaTypeId)>,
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
        if let (Some(proof), Some(loan)) = (view, self.inout_loan(symbol)) {
            return self.take_lent_payload(receiver, (symbol, loan), proof, span);
        }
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
        // 外围循环正借着其中一个元素时，载荷不能整体取出。
        if self.iterates_inside(receiver)? {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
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

    /// `symbol` 的独占借用，直接指向可以改写的值。判空后的可空形参借到的是可空包装，须经
    /// `mutation_owner` 取出载荷。
    pub(in crate::ssa::refine::build) fn writable_loan(
        &self,
        receiver: ExpressionId,
        symbol: UnitSymbolId,
    ) -> Result<Option<Slot>, LoweringError> {
        let root = self.ungrouped_expr(receiver)?;
        let narrowed = self.inputs.typed.non_null_use(self.unit(root)).is_some();
        Ok(self.inout_loan(symbol).filter(|_| !narrowed))
    }

    /// 判空后的 `inout` 形参：以空值换出调用方的可空所有者，再取出其中的载荷。取出到放回之间
    /// 没有其他求值，调用方始终看到完整的值。
    fn take_lent_payload(
        &mut self,
        receiver: ExpressionId,
        (symbol, loan): (UnitSymbolId, Slot),
        view: Slot,
        span: Span,
    ) -> Result<MutationOwner, LoweringError> {
        if self.iterates_inside(receiver)? {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        let (
            EntityType::Loan { target: inner, .. },
            EntityType::Loan {
                target: nullable, ..
            },
        ) = (self.body.slots[view.0], self.body.slots[loan.0])
        else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        self.end_views_of(symbol, span)?;
        let empty = self.value(
            ROp::NullableNull { nullable },
            EntityType::Value(nullable),
            span,
        )?;
        let access = self.value(
            ROp::ExclusiveRootReborrow { source: loan },
            EntityType::Loan {
                kind: LoanKind::Exclusive,
                target: nullable,
            },
            span,
        )?;
        let owner = self.value(
            ROp::InoutExchange {
                loan: access,
                replacement: empty,
            },
            EntityType::Value(nullable),
            span,
        )?;
        let proof = self.present_view(owner, inner, span)?.0;
        let slot = self.value(
            ROp::NullableTake { owner, proof },
            EntityType::Value(inner),
            span,
        )?;
        Ok(MutationOwner {
            slot,
            nullable: Some((symbol, loan, inner)),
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
        let nullable = match self.body.slots[binding.0] {
            EntityType::Value(nullable) => nullable,
            EntityType::Loan { .. } => {
                self.store_lent_payload(owner, span)?;
                self.reprove_owner(symbol, binding, inner, span)?;
                return Ok(());
            }
            EntityType::Place(_) => return Err(error(LoweringErrorKind::InvalidModel, span)),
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

    /// 把取出的载荷放回 `inout` 形参的存储，不重新取得视图。
    pub(in crate::ssa::refine::build) fn store_lent_payload(
        &mut self,
        owner: MutationOwner,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some((_, loan, _)) = owner.nullable else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        let EntityType::Loan {
            target: nullable, ..
        } = self.body.slots[loan.0]
        else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        let value = self.value(
            ROp::NullableWrap {
                nullable,
                owner: owner.slot,
            },
            EntityType::Value(nullable),
            span,
        )?;
        // 调用方的存储此刻是空值，替换时没有旧载荷需要析构。
        self.push(ROp::LoanReplace { loan, value }, Vec::new(), span)
    }

    /// `expression` 原地改写的根绑定：容器成员调用、元素或字段赋值、`Map` 写入与 `inout`
    /// 方法调用。沿字段链走到根，`h.xs.add(1)` 与 `h.p.n = 2` 都改写 `h`。
    pub(in crate::ssa::refine::build) fn mutated_root(
        &self,
        expression: ExpressionId,
        payload: &Expression,
    ) -> Option<UnitSymbolId> {
        let mut receiver = self.mutated_receiver(expression, payload)?;
        while let Some(owner) = self.projected_receiver(receiver) {
            receiver = owner;
        }
        let root = self.ungrouped_expr(receiver).ok()?;
        match self.node(root).ok()? {
            (Expression::Name, span) => self.reference(span).ok(),
            _ => None,
        }
    }

    /// 被 `expression` 就地改写的容器或对象；整体重新赋值不算。
    pub(in crate::ssa::refine::build) fn mutated_receiver(
        &self,
        expression: ExpressionId,
        payload: &Expression,
    ) -> Option<ExpressionId> {
        let typed = self.inputs.typed;
        let id = self.unit(expression);
        Some(if let Expression::Assignment { target, .. } = payload {
            let target = self.ungrouped_expr(*target).ok()?;
            typed.element_place(self.unit(target)).map_or_else(
                || self.projected_receiver(target),
                |place| Some(place.receiver().expression()),
            )?
        } else if let Some(receiver) = typed.call(id).and_then(|call| call.receiver()) {
            match receiver.origin() {
                UnitCallReceiverOrigin::Expression(origin)
                    if receiver.mode() == ParameterMode::Inout =>
                {
                    origin.expression()
                }
                _ => return None,
            }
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
                .or_else(|| typed.map_remove(id).map(|call| call.receiver()))?
                .expression()
        })
    }

    /// 字段投影 `owner.f` 的 `owner`。
    fn projected_receiver(&self, expression: ExpressionId) -> Option<ExpressionId> {
        let root = self.ungrouped_expr(expression).ok()?;
        match self
            .inputs
            .typed
            .aggregate_projection(self.unit(root))?
            .receiver()
        {
            UnitAggregateProjectionReceiver::Expression(owner) => Some(owner.expression()),
            UnitAggregateProjectionReceiver::This(_) => None,
        }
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
        let (source, reborrow) = self.shared_test_source(owner, span)?;
        let (view, present) = self.present_view(source, inner, span)?;
        if let Some(loan) = reborrow {
            self.view_parents.insert(view, vec![loan]);
        }
        let proof = self.guard_view(symbol, view, present, None);
        self.active_views.push(proof);
        Ok(view)
    }

    /// 判空所用的来源。独占借用中的类、容器与内联值须先转为共享再借用，它持续到载荷视图归还；
    /// `String` 与 `Rc` 可以直接从独占借用判空。
    pub(in crate::ssa::refine::build) fn shared_test_source(
        &mut self,
        source: Slot,
        span: Span,
    ) -> Result<(Slot, Option<Slot>), LoweringError> {
        let EntityType::Loan {
            kind: LoanKind::Exclusive,
            target,
        } = self.body.slots[source.0]
        else {
            return Ok((source, None));
        };
        let types = self.types.ssa_types;
        if let Some(
            SsaTypeKind::InlineNullable { inner, .. } | SsaTypeKind::NullableHandle { inner },
        ) = types.get(target.index())
            && matches!(
                types.get(inner.index()),
                Some(SsaTypeKind::StringOwner | SsaTypeKind::SharedOwner { .. })
            )
        {
            return Ok((source, None));
        }
        let loan = self.value(
            ROp::SharedReborrow { source },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )?;
        Ok((loan, Some(loan)))
    }

    /// 前端已证明 `owner` 非空：取得载荷视图，不可达的空值边以 `Abort` 收口。
    fn present_view(
        &mut self,
        owner: Slot,
        inner: SsaTypeId,
        span: Span,
    ) -> Result<(Slot, BlockRef), LoweringError> {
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
        Ok((view, present))
    }
}
