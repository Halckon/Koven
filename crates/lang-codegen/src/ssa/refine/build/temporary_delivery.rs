//! Temporary ownership registration and delivery in the slot CFG.
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::Expression,
    type_checking::{ParameterMode, UnitExpressionId},
};

use super::Builder;
use crate::ssa::{lowering_support::LoweringError, refine::body::Slot};

impl Builder<'_, '_> {
    /// The named owner a pending argument value was moved out of.
    pub(super) fn pending_symbol(&self, expression: UnitExpressionId) -> Option<UnitSymbolId> {
        if self.taken_arguments.contains(&expression)
            || expression.source_unit() != self.inputs.source_unit
            || self
                .inputs
                .constant_owned
                .is_some_and(|owned| owned.materialization_at(expression).is_some())
        {
            return None;
        }
        let (payload, span) = self.node(expression.expression()).ok()?;
        matches!(payload, Expression::Name)
            .then(|| self.reference(span).ok())
            .flatten()
    }

    /// Records a MoveOnly temporary so its published drop or delivery can find it; a
    /// value a jump may abandon before its call (a pending argument) is recorded too.
    pub(super) fn register_temporary(
        &mut self,
        expression: ExpressionId,
        slot: Slot,
    ) -> Result<(), LoweringError> {
        self.owner_result(self.unit(expression), slot)?;
        let ty = self.expression_type(expression)?;
        let unit = self.unit(expression);
        let pending = self.inputs.owned.drops().iter().any(|fact| {
            matches!(fact.point(), UnitDropPoint::ControlTransfer(_))
                && fact.target() == UnitDropTarget::Temporary(unit)
        });
        let is_const_temp = self
            .inputs
            .constant_owned
            .is_some_and(|owned| owned.materialization_at(unit).is_some());
        // 无状态 `object` 单例没有资源：frontend drop 规划从不为它发布 drop 或交付，
        // 登记后只会残留在 `temporaries` 中，令 `?` 等出口保守门误判有待清理临时值。
        if self.move_only(ty)
            && !self.is_object_type(ty)
            && (pending
                || is_const_temp
                || self.inputs.typed.expression_category(unit)
                    == Some(lang_frontend::type_checking::ExpressionCategory::Temporary))
        {
            self.temporaries.insert(self.unit(expression), slot);
        }
        Ok(())
    }

    /// Grouping may register several names for one slot. Keep the exact frontend owner
    /// until the corresponding drop or delivery consumes it.
    pub(super) fn clear_temporary_group_aliases(
        &mut self,
        mut source: ExpressionId,
        owner: UnitExpressionId,
        slot: Slot,
    ) -> Result<(), LoweringError> {
        loop {
            let id = self.unit(source);
            if id != owner && self.temporaries.get(&id) == Some(&slot) {
                self.temporaries.remove(&id);
            }
            let (Expression::Group { expression }, _) = self.node(source)? else {
                break;
            };
            source = expression;
        }
        Ok(())
    }

    /// A recorded temporary now lives in `slot` (its adapted value).
    pub(super) fn repoint_temporary(&mut self, mut expression: ExpressionId, slot: Slot) {
        if let Some(recorded) = self.temporaries.get_mut(&self.unit(expression)) {
            *recorded = slot;
        }
        while let Ok((Expression::Group { expression: inner }, _)) = self.node(expression) {
            expression = inner;
            if let Some(recorded) = self.temporaries.get_mut(&self.unit(expression)) {
                *recorded = slot;
            }
        }
    }

    /// The temporary is delivered by value; its owner obligation moves with it. A
    /// delivered MoveOnly named owner is gone on this path: a later exit drop skips it.
    pub(super) fn deliver(&mut self, expression: ExpressionId) {
        self.temporaries.remove(&self.unit(expression));
        let mut root = expression;
        while let Ok((Expression::Group { expression: inner }, _)) = self.node(root) {
            root = inner;
            self.temporaries.remove(&self.unit(root));
        }
        if matches!(self.node(root), Ok((Expression::This, _)))
            && self
                .inputs
                .receiver
                .is_some_and(|r| r.mode == ParameterMode::Value && self.move_only(r.ty))
        {
            self.deliver_this();
        }
        if !self.taken_arguments.contains(&self.unit(expression))
            && let Some(symbol) = self.pending_symbol(self.unit(root))
            && self.bindings.contains_key(&symbol)
            && self
                .expression_type(root)
                .is_ok_and(|ty| self.move_only(ty))
        {
            self.sync_dead();
            self.dead.insert(symbol);
        }
    }

    pub(in crate::ssa::refine) fn deliver_this(&mut self) {
        self.sync_dead();
        self.this_dead = true;
    }
}
