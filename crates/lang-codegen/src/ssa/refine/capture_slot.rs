//! ADR-0036：被可写闭包捕获的局部变量改用持久根槽。
use lang_frontend::{
    name_resolution::UnitSymbolId, ownership_checking::LoanKind as CheckedLoanKind,
    type_checking::ParameterMode,
};

use super::{RefineBody, RefineInputs};
use crate::ssa::model::{ClosureCaptureOperand, EntityData, EntityType, LoanId, LoanKind};

/// 借用捕获的环境操作数：独占借用由环境接管，其余按共享捕获。
pub(super) fn operand(loan: LoanId, entity: Option<&EntityData>) -> ClosureCaptureOperand {
    match entity.map(|entity| entity.ty) {
        Some(EntityType::Loan {
            kind: LoanKind::Exclusive,
            ..
        }) => ClosureCaptureOperand::Exclusive(loan),
        _ => ClosureCaptureOperand::Shared(loan),
    }
}

impl RefineInputs<'_> {
    /// 本函数体自有、又被有环境的闭包可写捕获的绑定：它的存储是根槽，不是 SSA 值。
    pub(super) fn lives_in_slot(&self, symbol: UnitSymbolId) -> bool {
        self.callables.values().any(|callable| {
            callable.captures.iter().any(|capture| {
                capture.symbol == symbol && capture.borrow_kind == Some(CheckedLoanKind::Exclusive)
            })
        }) && !self.is_receiver_capture(symbol)
            && !matches!(&self.body, RefineBody::Lambda(thunk)
                if thunk.captures.iter().any(|capture| capture.symbol == symbol))
            && self
                .parameters
                .iter()
                .zip(&self.modes)
                .find(|(formal, _)| **formal == symbol)
                .is_none_or(|(_, mode)| *mode == ParameterMode::Value)
    }
}
