//! SPEC-1392：class 字段里的 Map 与对象字段键。查询时共享借用字段，不移出父对象。
use lang_frontend::{
    ast::ExpressionId, ownership_checking::UnitDropPoint, type_checking::UnitTypeId,
};

use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    refine::{
        body::{ROp, Slot},
        build::Builder,
    },
};

/// 一次查询借用的 Map；`parents` 只在接收者是字段时存在，借用本身登记在 `pending_call_loans`。
pub(super) struct FieldMap {
    pub(super) loan: Slot,
    parents: Vec<ExpressionId>,
}

impl Builder<'_, '_> {
    /// 借用字段里的 Map；接收者不是字段时返回 `None`。
    pub(super) fn field_map(
        &mut self,
        receiver: ExpressionId,
    ) -> Result<Option<FieldMap>, LoweringError> {
        if !self.inputs.stable_field_place(receiver) {
            return Ok(None);
        }
        let (loan, created, parents) = self.field_projection_loan(receiver, self.span(receiver))?;
        self.pending_call_loans.extend(created);
        Ok(Some(FieldMap { loan, parents }))
    }

    /// `h.m[k]` 与 `k in h.m`。字段链没有副作用，因此在键求值之后才借用 Map：键提前离开时
    /// 不留下待归还的借用。键提前离开则返回 `None`。
    pub(super) fn field_map_query(
        &mut self,
        expression: ExpressionId,
        [receiver, key]: [ExpressionId; 2],
        key_ty: UnitTypeId,
        query: impl FnOnce(Slot, Slot) -> ROp,
    ) -> Result<Option<Slot>, LoweringError> {
        let span = self.span(expression);
        let loans = self.pending_call_loans.len();
        let Some(key) = self.map_query_key(key, key_ty)? else {
            return Ok(None);
        };
        let map = self
            .field_map(receiver)?
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let result = self.typed_value(query(map.loan, key), expression)?;
        self.end_query_key_loans(loans, span)?;
        self.drops(UnitDropPoint::CallReturn(self.unit(expression)))?;
        self.finish_field_map(map, receiver)?;
        Ok(Some(result))
    }

    /// 查询完成：字段链上各父对象在最后一次使用后析构。
    pub(super) fn finish_field_map(
        &mut self,
        map: FieldMap,
        receiver: ExpressionId,
    ) -> Result<(), LoweringError> {
        for parent in map.parents.into_iter().chain([receiver]) {
            self.drops(UnitDropPoint::AfterExpression(self.unit(parent)))?;
        }
        Ok(())
    }

    /// 对象字段作查询键时就地借出；借用登记在 `pending_call_loans`。
    pub(super) fn field_key_loan(
        &mut self,
        key: ExpressionId,
        key_ty: UnitTypeId,
    ) -> Result<Option<Slot>, LoweringError> {
        if !self.move_only(key_ty) || !self.inputs.stable_field_place(key) {
            return Ok(None);
        }
        let (loan, created, _) = self.field_projection_loan(key, self.span(key))?;
        self.pending_call_loans.extend(created);
        Ok(Some(loan))
    }
}
