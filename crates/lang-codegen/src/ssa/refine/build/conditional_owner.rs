//! ADR-0053：按前端事实把部分路径移走的资源存入隐藏的 `T?`，空表示已移走。
use lang_frontend::ownership_checking::{
    UnitConditionalOwnerEdge as Edge, UnitConditionalOwnerState as Custody,
};

use super::*;
use crate::ssa::model::SsaTypeKind;

impl Builder<'_, '_> {
    /// 在合流的一条入边上填写隐藏槽。必须紧接在该边的析构之后、跳转之前调用。
    pub(super) fn conditional_owner_edge(
        &mut self,
        edge: Edge,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(facts) = self.inputs.owned.conditional_owners() else {
            return Ok(());
        };
        let rows = facts.edge(edge);
        if rows.is_empty() || self.block.is_none() {
            return Ok(());
        }
        self.sync_dead();
        for &(symbol, custody) in rows {
            let ty = self
                .symbol_type(symbol)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            if !self.move_only(ty) {
                continue;
            }
            let slot = self.conditional_owner_slot(symbol, span)?;
            let EntityType::Value(nullable) = self.body.slots[slot.0] else {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            };
            match custody {
                Custody::Held => {
                    let owner = self.held_owner(symbol, span)?;
                    let op = if self.body.slots[owner.0] == EntityType::Value(nullable) {
                        ROp::Alias { source: owner }
                    } else {
                        ROp::NullableWrap { nullable, owner }
                    };
                    self.push(op, vec![slot], span)?;
                }
                Custody::Moved => {
                    self.push(ROp::NullableNull { nullable }, vec![slot], span)?;
                }
                Custody::Conditional => {}
            }
            // 合流后绑定重新带有析构义务；来路上的“已移走”只属于那条边。
            self.dead.remove(&symbol);
        }
        Ok(())
    }

    /// `point` 释放的是隐藏槽时返回它。
    pub(super) fn conditional_drop_slot(
        &mut self,
        point: UnitDropPoint,
        symbol: UnitSymbolId,
        span: Span,
    ) -> Result<Option<Slot>, LoweringError> {
        if self
            .inputs
            .owned
            .conditional_owners()
            .is_some_and(|facts| facts.drops_at(point, symbol))
        {
            self.conditional_owner_slot(symbol, span).map(Some)
        } else {
            Ok(None)
        }
    }

    /// 从绑定（或 ADR-0036 根槽）取出仍持有的整个值。
    fn held_owner(&mut self, symbol: UnitSymbolId, span: Span) -> Result<Slot, LoweringError> {
        if self.dead.contains(&symbol) {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        self.end_views_of(symbol, span)?;
        self.forget_narrowing(symbol);
        match self.close_slot(symbol, span)? {
            Some(owner) => Ok(owner),
            None => self
                .bindings
                .get(&symbol)
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span)),
        }
    }

    /// 每个绑定在一个函数体中只用一个隐藏槽；各处合流都改写同一个槽。
    fn conditional_owner_slot(
        &mut self,
        symbol: UnitSymbolId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        if let Some(&slot) = self.conditional_owners.get(&symbol) {
            return Ok(slot);
        }
        let ty = self
            .symbol_type(symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let owner = self.ssa_type(ty, span)?;
        let nullable = if matches!(
            self.inputs.typed.types().get(ty),
            Some(UnitTypeKind::Nullable(_))
        ) {
            owner
        } else {
            self.optional_storage(owner)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
        };
        let slot = self.body.slot(EntityType::Value(nullable));
        self.conditional_owners.insert(symbol, slot);
        Ok(slot)
    }

    /// `prepare_types` 已登记的 `T?`；Map 用自己的可空聚合。
    fn optional_storage(&self, owner: SsaTypeId) -> Option<SsaTypeId> {
        let handle = self.types.ssa_types.iter().position(|kind| {
            matches!(kind, SsaTypeKind::NullableHandle { inner }
                | SsaTypeKind::InlineNullable { inner, .. } if *inner == owner)
        });
        handle
            .map(|index| SsaTypeId {
                module: owner.module(),
                index,
            })
            .or_else(|| {
                self.types
                    .nullable_maps
                    .iter()
                    .find(|(_, inner)| **inner == owner)
                    .map(|(&nullable, _)| nullable)
            })
    }
}
