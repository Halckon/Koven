//! String operands of `when`: borrowed candidates and borrowed field subjects.
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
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
    refine::{
        body::{BlockRef, ROp},
        nullable_when::StringWhenBorrow,
    },
};

/// `null` 落空边上的非空视图：主体、视图与主体自身的借用。
pub(super) type StringView = (UnitSymbolId, Slot, Option<Slot>);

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
            let (loan, loans, _) = if let Some((root, _)) = self.inputs.rc_value_access(field) {
                self.rc_payload_loan(root, span)?
            } else {
                self.field_projection_loan(field, span)?
            };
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

    /// 进入以非空身份读取主体的分支。排在 `null` 之前的分支由候选相等证明非空，就地重新取得视图。
    pub(super) fn enter_string_view(
        &mut self,
        borrow: &StringWhenBorrow,
        view: Option<StringView>,
        body: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        if let Some((symbol, slot, borrowed_source)) = view {
            let view = self.guard_view(symbol, slot, body, borrowed_source);
            self.active_views.push(view);
            return Ok(());
        }
        let owner = *self
            .borrowed
            .get(&borrow.symbol)
            .or_else(|| self.bindings.get(&borrow.symbol))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let inner = self.ssa_type(borrow.inner, span)?;
        self.reprove_owner(borrow.symbol, owner, inner, span)?;
        Ok(())
    }

    /// 分支不以非空身份读取主体时，归还 `null` 落空边上形成的视图。
    pub(super) fn end_string_view(
        &mut self,
        view: Option<StringView>,
        span: Span,
    ) -> Result<(), LoweringError> {
        view.map_or(Ok(()), |(_, loan, _)| {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)
        })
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

    pub(super) fn string_when_field_drops(
        &self,
        field_loans: &[Slot],
        subject: Option<ExpressionId>,
    ) -> Vec<(
        usize,
        lang_frontend::ownership_checking::UnitDropTarget,
        Span,
    )> {
        match (!field_loans.is_empty()).then_some(subject).flatten() {
            Some(field) => self.collect_drops(UnitDropPoint::AfterExpression(self.unit(field))),
            None => Vec::new(),
        }
    }

    pub(super) fn string_when_field_candidate(
        &mut self,
        condition: ExpressionId,
        span: Span,
    ) -> Result<(Slot, Vec<Slot>), LoweringError> {
        let (loan, loans, _) = if let Some((root, _)) = self.inputs.rc_value_access(condition) {
            self.rc_payload_loan(root, span)?
        } else {
            self.field_projection_loan(condition, span)?
        };
        Ok((loan, loans))
    }
}
