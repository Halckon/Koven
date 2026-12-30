//! `T?` 查询键在借用位置的操作数：具名键原地借出，不移动也不复制。
use lang_frontend::{
    ast::ExpressionId, name_resolution::UnitSymbolId, source::Span, type_checking::UnitTypeId,
};

use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::{
        body::{ROp, Slot},
        build::{Builder, Lowered, range_borrow::BorrowCallOperand},
    },
};

impl Builder<'_, '_> {
    /// 已判空且自有的名字：原绑定就是键值，查询只读它。
    pub(super) fn nullable_key_binding(
        &mut self,
        key: ExpressionId,
        key_ty: UnitTypeId,
    ) -> Result<Option<Slot>, LoweringError> {
        let Some((symbol, true)) = self.nullable_query_key(key, key_ty) else {
            return Ok(None);
        };
        self.sync_dead();
        self.bindings
            .get(&symbol)
            .copied()
            .filter(|_| !self.dead.contains(&symbol))
            .map(Some)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, self.span(key)))
    }

    /// 已判空的借用形参直接交出其借用；同布局的 `T` 借出后改为 `T?` 视图。
    /// 新建的借用登记在 `pending_call_loans`，由 `end_query_key_loans` 归还。
    pub(super) fn lent_nullable_key(
        &mut self,
        key: ExpressionId,
        key_ty: UnitTypeId,
    ) -> Result<Option<Slot>, LoweringError> {
        let Some((symbol, declared_nullable)) = self.nullable_query_key(key, key_ty) else {
            return Ok(None);
        };
        let borrowed = self.borrowed.get(&symbol).copied();
        if declared_nullable {
            return Ok(borrowed);
        }
        let span = self.span(key);
        let source = if let Some(loan) = borrowed {
            loan
        } else {
            let root = self.ungrouped_expr(key)?;
            let owner = self.owner_name(root, self.span(root))?;
            let loan = self.lend(owner, LoanKind::Shared, span)?.loan;
            self.pending_call_loans.push(loan);
            loan
        };
        let target = self.ssa_type(self.c(key_ty), span)?;
        let view = self.value(
            ROp::SharedReborrow { source },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )?;
        self.pending_call_loans.push(view);
        Ok(Some(view))
    }

    /// 按值读取的查询键。`mk().n` 的父对象由查询完成点析构，这里只借用它读出字段。
    pub(super) fn query_key_value(
        &mut self,
        key: ExpressionId,
    ) -> Result<Option<Slot>, LoweringError> {
        if self.inputs.is_temporary_field_operand(key) {
            return match self.read_projected_field(key, self.span(key))? {
                Lowered::Value(value) => Ok(Some(value)),
                Lowered::Diverged => Ok(None),
                Lowered::Unit => Err(error(LoweringErrorKind::MissingFact, self.span(key))),
            };
        }
        self.required_element(key)
    }

    /// 查询操作已读完键，按相反次序归还本次为键新建的借用。
    pub(super) fn end_query_key_loans(
        &mut self,
        boundary: usize,
        span: Span,
    ) -> Result<(), LoweringError> {
        for loan in self
            .pending_call_loans
            .split_off(boundary)
            .into_iter()
            .rev()
        {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        Ok(())
    }

    /// `requireValue` 的键借用；返回值沿用调用实参的 `(借用, 待归还, 读取点)`。
    pub(in crate::ssa::refine::build) fn require_key_operand(
        &mut self,
        key: ExpressionId,
        key_ty: UnitTypeId,
        span: Span,
    ) -> Result<Option<BorrowCallOperand>, LoweringError> {
        let boundary = self.pending_call_loans.len();
        if let Some(loan) = self.lent_nullable_key(key, key_ty)? {
            let created = self.pending_call_loans.split_off(boundary);
            return Ok(Some((loan, created, Some(key))));
        }
        if let Some(owner) = self.nullable_key_binding(key, key_ty)? {
            let loan = self.lend(owner, LoanKind::Shared, span)?.loan;
            return Ok(Some((loan, vec![loan], Some(key))));
        }
        let lift = (self.expression_type(key)? != key_ty).then_some(key_ty);
        self.borrow_call_operand_loan(key, lift, span)
    }

    /// Copyable 的键已按值读取并装入可空层，不走原地借出。
    fn nullable_query_key(
        &self,
        key: ExpressionId,
        key_ty: UnitTypeId,
    ) -> Option<(UnitSymbolId, bool)> {
        let key_ty = self.c(key_ty);
        self.move_only(key_ty)
            .then(|| self.inputs.nullable_query_key(key, key_ty))
            .flatten()
    }
}
