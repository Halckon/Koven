//! Sealed alternatives for one synchronous map action, never a merged callable.
use super::{UnitDropFact, UnitLoanFact};
use crate::{name_resolution::UnitSymbolId, type_checking::UnitExpressionId};

/// One action temporary retired at call return, with two possible concrete environments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitMapCallbackChoice {
    pub(super) split: UnitExpressionId,
    pub(super) arms: [(UnitExpressionId, UnitSymbolId); 2],
    pub(super) loan: UnitLoanFact,
    pub(super) flat: UnitDropFact,
}

impl UnitMapCallbackChoice {
    /// Map call, selecting if, canonical action operand.
    pub fn points(&self) -> (UnitExpressionId, UnitExpressionId, UnitExpressionId) {
        (self.loan.call(), self.split, self.loan.argument())
    }
    /// Ungrouped literal and live shared backing in then/else order.
    pub fn arms(&self) -> [(UnitExpressionId, UnitSymbolId); 2] {
        self.arms
    }
    /// Actual shared action loan removed on normal return.
    pub fn loan(&self) -> &UnitLoanFact {
        &self.loan
    }
    /// Unique original action temporary. Neither backing is consumed.
    pub fn flat_drop(&self) -> &UnitDropFact {
        &self.flat
    }
}
