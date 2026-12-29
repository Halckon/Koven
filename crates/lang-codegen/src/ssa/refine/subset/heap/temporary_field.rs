//! Admit only a complete owned temporary field read and its exact parent cleanup.
use super::*;
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
};

impl Checker<'_, '_> {
    /// 自由函数（没有接收者）返回的自有类实例。
    pub(super) fn owned_factory_result(&self, expression: ExpressionId) -> bool {
        use lang_frontend::type_checking::UnitCallTarget;
        self.owned_call_result(expression)
            && self
                .inputs
                .typed
                .call(self.id(expression))
                .is_some_and(|call| {
                    matches!(call.target(), UnitCallTarget::Declaration(_))
                        && call.receiver().is_none()
                })
    }

    /// 任意调用返回的自有类实例；读完字段后由调用方析构。
    pub(super) fn owned_call_result(&self, expression: ExpressionId) -> bool {
        use lang_frontend::type_checking::CallableResultSource;
        self.inputs
            .typed
            .call(self.id(expression))
            .is_some_and(|call| {
                call.result_source() == CallableResultSource::Owned
                    && self
                        .expression_type(expression)
                        .is_some_and(|ty| self.class(ty))
            })
    }

    /// `mk().f` 作内建只读运算的操作数时，须保留到运算完成的自有临时父对象。
    pub(in crate::ssa::refine::subset) fn temporary_operand_parent(
        &self,
        operand: ExpressionId,
    ) -> Option<lang_frontend::type_checking::UnitExpressionId> {
        self.inputs.field_chain_temporary(operand).filter(|parent| {
            self.inputs.is_temporary_field_operand(operand)
                && self
                    .inputs
                    .is_retired_parent(self.ungrouped(parent.expression()))
        })
    }

    /// 临时父对象的字段就地借用到运算完成；提前退出时构造端先归还借用，再析构父对象。
    pub(in crate::ssa::refine::subset) fn temporary_field_operand(
        &mut self,
        operand: ExpressionId,
        field: lang_frontend::type_checking::UnitTypeId,
    ) -> Option<bool> {
        let parent = self.temporary_operand_parent(operand)?;
        let ok = self.shared_field_read_type(operand, Some(parent)) == Some(field);
        if ok {
            self.temporary_field_parents.insert(parent);
        }
        self.migrated |= ok;
        Some(ok)
    }

    /// Preserve the existing factory-prefix cleanup proof before the generic
    /// non-completing receiver path. None leaves all other main routes unchanged.
    /// Once matched, failure is final: expression checking may mutate this checker.
    pub(super) fn non_dispatching_factory_projection(
        &mut self,
        expression: ExpressionId,
        receiver: ExpressionId,
    ) -> Option<bool> {
        let id = self.id(expression);
        let receiver_id = self.id(receiver);
        let projection = self.inputs.typed.aggregate_projection(id)?;
        if projection.expression() != id
            || projection.kind() != UnitAggregateProjectionKind::Field
            || projection.receiver() != UnitAggregateProjectionReceiver::Expression(receiver_id)
            || self.expression_type_of(id) != Some(self.c(projection.ty()))
            || !self.storage_type(self.c(projection.ty()))
            || self.copyability_of(self.c(projection.ty())) != Copyability::Copyable
            || self.inputs.typed.expression_falls_through(receiver_id) != Some(false)
        {
            return None;
        }
        let call = self.ungrouped(receiver);
        if !self.owned_factory_result(call)
            || self.inputs.owned.call_may_dispatch(self.id(call)) != Some(false)
        {
            return None;
        }
        let field = projection.field();
        Some(self.temporary_field_read(receiver, call, field))
    }

    pub(super) fn temporary_field_read(
        &mut self,
        receiver_expression: ExpressionId,
        constructor: ExpressionId,
        field: UnitSymbolId,
    ) -> bool {
        let Some(owner) = self.expression_type(receiver_expression) else {
            return false;
        };
        let constructor_id = self.id(constructor);
        let receiver_id = self.id(receiver_expression);
        if self.inputs.typed.construction(constructor_id).is_some()
            && self.inputs.typed.expression_falls_through(receiver_id) == Some(false)
        {
            if !self.class_field(owner, field)
                || self.expression_type(constructor) != Some(owner)
                || self
                    .inputs
                    .owned
                    .drops()
                    .iter()
                    .any(|fact| fact.target() == UnitDropTarget::Temporary(constructor_id))
                || !self.terminated_construction(constructor)
            {
                return false;
            }
            self.migrated = true;
            return true;
        }
        if self.owned_factory_result(constructor)
            && self.inputs.typed.expression_falls_through(receiver_id) == Some(false)
            && self.inputs.owned.call_may_dispatch(constructor_id) == Some(false)
        {
            if !self.class_field(owner, field)
                || self.expression_type(constructor) != Some(owner)
                || self
                    .inputs
                    .owned
                    .drops()
                    .iter()
                    .any(|fact| fact.target() == UnitDropTarget::Temporary(constructor_id))
                || !self.expression(constructor)
            {
                return false;
            }
            self.non_dispatching_field_calls.insert(constructor_id);
            self.migrated = true;
            return true;
        }
        let retired = self.inputs.retired_parent_name(receiver_expression);
        let retired_id = self.id(retired);
        let cleanup = self
            .inputs
            .owned
            .drops()
            .iter()
            .filter(|fact| {
                // 字段作调用的借用接收者（`mk().n.toString()`）时，父对象存活到该调用返回。
                (fact.point() == UnitDropPoint::AfterExpression(receiver_id)
                    || matches!(fact.point(), UnitDropPoint::CallReturn(_)))
                    && fact.target() == UnitDropTarget::Temporary(retired_id)
                    && self
                        .inputs
                        .parsed
                        .ast()
                        .expressions()
                        .get(retired)
                        .is_ok_and(|node| fact.value_origin() == node.span())
            })
            .count();
        if cleanup != 1
            || !self.class_field(owner, field)
            || self.expression_type(constructor) != Some(owner)
            || !self.expression(constructor)
        {
            return false;
        }
        self.migrated = true;
        true
    }
}
