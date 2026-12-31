//! ADR-0036 根槽绑定的登记、移走、再借与 thunk 入口。
//!
//! 槽在构建期是一条独占借用，与 `inout` 形参共用原地改写路径；整体移走、析构和重新初始化才需要这里的操作。
use lang_frontend::{
    name_resolution::UnitSymbolId, ownership_checking::LoanKind as CheckedLoanKind, source::Span,
    type_checking::UnitTypeId,
};

use super::Builder;
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::{
        RefineThunkCapture,
        body::{ROp, Slot},
    },
};

impl Builder<'_, '_> {
    /// 登记一个自有绑定；根槽绑定先把初值写入槽。
    pub(super) fn bind_owned(
        &mut self,
        symbol: UnitSymbolId,
        value: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        if !self.inputs.lives_in_slot(symbol) {
            self.bindings.insert(symbol, value);
            return Ok(());
        }
        let EntityType::Value(target) = self.body.slots[value.0] else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        let slot = match self.borrowed.get(&symbol) {
            Some(&slot) => slot,
            None => self.body.slot(EntityType::Loan {
                kind: LoanKind::Exclusive,
                target,
            }),
        };
        self.push(ROp::SlotOpen { value }, vec![slot], span)?;
        self.borrowed.insert(symbol, slot);
        Ok(())
    }

    /// 根槽绑定被整体移走或析构：结束仍打开的视图，归还槽并取出当前值；已暂时取出时没有槽。
    pub(super) fn close_slot(
        &mut self,
        symbol: UnitSymbolId,
        span: Span,
    ) -> Result<Option<Slot>, LoweringError> {
        if !self.inputs.lives_in_slot(symbol) || self.bindings.contains_key(&symbol) {
            return Ok(None);
        }
        let slot = *self
            .borrowed
            .get(&symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let EntityType::Loan { target, .. } = self.body.slots[slot.0] else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        self.end_views_of(symbol, span)?;
        self.forget_narrowing(symbol);
        self.value(ROp::SlotClose { slot }, EntityType::Value(target), span)
            .map(Some)
    }

    /// 按值读取经借用访问的绑定：可复制的值经借用读出；MoveOnly 只能是根槽绑定，读到就是整体移走。
    pub(super) fn read_lent_name(
        &mut self,
        symbol: UnitSymbolId,
        loan: Slot,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let EntityType::Loan { target, .. } = self.body.slots[loan.0] else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        if self
            .symbol_type(symbol)
            .is_some_and(|ty| self.move_only(ty))
            && let Some(owner) = self.close_slot(symbol, span)?
        {
            self.sync_dead();
            self.dead.insert(symbol);
            return Ok(owner);
        }
        self.value(ROp::ReadLoan { loan }, EntityType::Value(target), span)
    }

    /// 判空后按值读到根槽绑定：取出整个可空值，只留下载荷。
    pub(super) fn take_slot_payload(
        &mut self,
        symbol: UnitSymbolId,
        payload: UnitTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let ty = self.ssa_type(payload, span)?;
        self.taking_from_slot(symbol, span, |this| {
            let owner = *this
                .bindings
                .get(&symbol)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let proof = this.reprove_owner(symbol, owner, ty, span)?;
            this.take_nullable_owner(symbol, owner, proof, ty, span)
        })
    }

    /// 判空后移走根槽中的载荷：先取出整个可空值，再按自有绑定处理。`borrowed` 与 `bindings` 不区分路径，
    /// 另一条边上绑定仍在槽里，因此处理完恢复原来的登记。
    pub(super) fn taking_from_slot<T>(
        &mut self,
        symbol: UnitSymbolId,
        span: Span,
        take: impl FnOnce(&mut Self) -> Result<T, LoweringError>,
    ) -> Result<T, LoweringError> {
        self.sync_dead();
        if self.dead.contains(&symbol) {
            return take(self);
        }
        let Some(owner) = self.close_slot(symbol, span)? else {
            return take(self);
        };
        let slot = self.borrowed.remove(&symbol);
        self.bindings.insert(symbol, owner);
        let taken = take(self);
        self.bindings.remove(&symbol);
        self.borrowed.extend(slot.map(|slot| (symbol, slot)));
        taken
    }

    /// 可写捕获：把整个槽再借给闭包环境，闭包析构时归还。
    pub(super) fn lend_capture_slot(
        &mut self,
        symbol: UnitSymbolId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        self.sync_dead();
        self.end_views_of(symbol, span)?;
        self.forget_narrowing(symbol);
        let source = self
            .inout_loan(symbol)
            .filter(|_| !self.dead.contains(&symbol))
            .ok_or_else(|| error(LoweringErrorKind::UnsupportedNode, span))?;
        self.value(
            ROp::ExclusiveRootReborrow { source },
            self.body.slots[source.0],
            span,
        )
    }

    /// thunk 入口：可写捕获从环境取回根槽的独占访问，返回前归还。
    pub(super) fn project_capture_slot(
        &mut self,
        environment: Slot,
        field: usize,
        capture: &RefineThunkCapture,
    ) -> Result<bool, LoweringError> {
        if capture.borrow_kind != Some(CheckedLoanKind::Exclusive) {
            return Ok(false);
        }
        let loan = self.value(
            ROp::SlotProject { environment, field },
            EntityType::Loan {
                kind: LoanKind::Exclusive,
                target: capture.target,
            },
            capture.span,
        )?;
        self.capture_loans.push(loan);
        self.borrowed.insert(capture.symbol, loan);
        Ok(true)
    }
}
