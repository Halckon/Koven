//! Same backing, independent Range loans: cleanup belongs to the one owner.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TerminalSeal {
    pub(super) point: UnitDropPoint,
    pub(super) control: UnitExpressionId,
    pub(super) owner: UnitSymbolId,
    pub(super) chains: [[UnitLoanFact; 3]; 2],
}

/// Two separately acquired shared chains across the same actual early and
/// normal terminal points, with exactly one backing owner obligation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub(super) consumer: UnitExpressionId,
    pub(super) item: UnitItemId,
    pub(super) early: TerminalSeal,
    pub(super) normal: TerminalSeal,
    pub(super) owner_drop: UnitDropFact,
    pub(super) owner_move: UnitExpressionId,
}

impl Receipt {
    /// Source-qualified actual function containing the consumer.
    pub fn item(&self) -> UnitItemId {
        self.item
    }
    /// Qualified synchronous consumer.
    pub fn consumer(&self) -> UnitExpressionId {
        self.consumer
    }
    /// Exact conditional final argument.
    pub fn control(&self) -> UnitExpressionId {
        self.early.control
    }
    /// Actual bare return while evaluating the final argument.
    pub fn early_point(&self) -> UnitDropPoint {
        self.early.point
    }
    /// Normal return of the actual paired consumer.
    pub fn normal_point(&self) -> UnitDropPoint {
        self.normal.point
    }
    /// Sole early backing Drop after both chains retire.
    pub fn owner_drop(&self) -> &UnitDropFact {
        &self.owner_drop
    }
    /// Sole normal owner transport operand after both chains retire.
    pub fn owner_move(&self) -> UnitExpressionId {
        self.owner_move
    }
    /// The original upstream, carrier source and outer loans for each operand.
    pub fn chains(&self) -> &[[UnitLoanFact; 3]; 2] {
        &self.early.chains
    }
}
