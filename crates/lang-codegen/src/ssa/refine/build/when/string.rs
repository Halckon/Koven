//! String operands of `when`: borrowed candidates and borrowed field subjects.
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::UnitDropPoint,
    parser::{Expression, WhenEntry},
    source::Span,
    type_checking::BuiltinType,
};

use super::{
    super::{Builder, Slot, field::OwnerRef},
    WhenSubject,
};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::body::ROp,
};

/// 源码顺序的最后一个条件；它落空后主体不再被读取。
pub(super) fn last_selector(entries: &[WhenEntry]) -> Option<(usize, usize)> {
    entries
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, entry)| Some((index, entry.conditions.len().checked_sub(1)?)))
}

impl Builder<'_, '_> {
    pub(super) fn string_when_name_candidate(
        &mut self,
        condition: ExpressionId,
        span: Span,
    ) -> Result<(Slot, Option<Slot>), LoweringError> {
        // `inout` 形参持有独占借用，比较期间只读重借。
        let owner = self.owner_loan(OwnerRef::Expression(condition), LoanKind::Shared, span)?;
        let owner = self.shared_operand(owner, span)?;
        Ok((owner.loan, owner.scoped.then_some(owner.loan)))
    }

    /// 字段主体与条件比较期间持有的借用链（SPEC-1393）。只看标记的主体读完即归还，
    /// 文本主体的借用由调用方在离开条件时归还。
    pub(super) fn field_when_subject(
        &mut self,
        control: ExpressionId,
        subject: ExpressionId,
        entries: &[WhenEntry],
    ) -> Result<Option<(WhenSubject, Vec<Slot>)>, LoweringError> {
        let span = self.span(subject);
        if let Some(field) = self.inputs.tested_when_subject(control, subject) {
            // 不能正常完成的主体在进入 `when` 时已经处理。
            let test = self
                .field_test(subject, field, span)?
                .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
            return Ok(Some((WhenSubject::Field(test), Vec::new())));
        }
        let field = self.ungroup_when(subject)?;
        let (loan, mut loans) = if self.inputs.string_field_subject(subject).is_some() {
            let (loan, loans, _) = self.field_projection_loan(field, span)?;
            (loan, loans)
        } else if self
            .inputs
            .nullable_when_descriptor(self.unit(control))
            .is_none()
            && let Some(loan) = self.inout_text(field)?
        {
            // 分支里以非空视图读取 `s` 时，视图直接借自形参；每次比较各自只读重借。
            if self
                .inputs
                .string_when_else_borrow(field, entries)
                .is_some()
            {
                self.drops(UnitDropPoint::AfterExpression(self.unit(field)))?;
                return Ok(Some((WhenSubject::Value(loan), Vec::new())));
            }
            // `when (s)` 的 `s` 是 `inout` 形参：比较期间只读重借，选中分支后可以替换它。
            let (loan, scoped) = self.string_when_name_candidate(field, span)?;
            (loan, scoped.into_iter().collect())
        } else {
            return Ok(None);
        };
        if last_selector(entries).is_none() {
            self.end_field_loans(&loans, span)?;
            self.drops(UnitDropPoint::AfterExpression(self.unit(field)))?;
            loans.clear();
        }
        Ok(Some((WhenSubject::Value(loan), loans)))
    }

    /// `String` 或 `String?` 的 `inout` 形参，且当前没有以非空视图读取它。
    fn inout_text(&self, expression: ExpressionId) -> Result<Option<Slot>, LoweringError> {
        let ty = self.expression_type(expression)?;
        let (Expression::Name, span) = self.node(expression)? else {
            return Ok(None);
        };
        let text = self.inputs.typed.types().builtin(BuiltinType::String) == Some(ty)
            || self.inputs.is_nullable_string(ty);
        if !text
            || self
                .inputs
                .typed
                .non_null_use(self.unit(expression))
                .is_some()
        {
            return Ok(None);
        }
        Ok(self
            .reference(span)
            .ok()
            .and_then(|symbol| self.inout_loan(symbol)))
    }

    /// 相等比较只接受共享借用；主体是 `inout` 形参自身的独占借用时只读重借一次。
    pub(in crate::ssa::refine::build) fn text_comparison_operand(
        &mut self,
        subject: Slot,
        span: Span,
    ) -> Result<(Slot, Option<Slot>), LoweringError> {
        let EntityType::Loan {
            kind: LoanKind::Exclusive,
            target,
        } = self.body.slots[subject.0]
        else {
            return Ok((subject, None));
        };
        let loan = self.value(
            ROp::SharedReborrow { source: subject },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )?;
        Ok((loan, Some(loan)))
    }

    /// 归还字段主体的借用链，后建立的先结束。
    pub(super) fn end_field_loans(
        &mut self,
        loans: &[Slot],
        span: Span,
    ) -> Result<(), LoweringError> {
        for &loan in loans.iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        Ok(())
    }
}
