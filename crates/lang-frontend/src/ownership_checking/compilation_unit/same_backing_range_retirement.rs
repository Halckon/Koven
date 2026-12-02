//! Same backing, independent Range loans: cleanup belongs to the one owner.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TerminalSeal {
    pub(super) point: UnitDropPoint,
    pub(super) control: UnitExpressionId,
    pub(super) owner: UnitSymbolId,
    pub(super) chains: Chains,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Chains {
    RangePair(Box<[[UnitLoanFact; 3]; 2]>),
    ListRange(Box<ListRangeChains>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ListRangeChains {
    pub(super) list: [UnitLoanFact; 2],
    pub(super) range: [UnitLoanFact; 3],
}

impl Chains {
    pub(super) fn children(&self) -> [&UnitLoanFact; 2] {
        match self {
            Self::RangePair(pair) => [&pair[0][2], &pair[1][2]],
            Self::ListRange(chains) => [&chains.list[1], &chains.range[2]],
        }
    }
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
    pub(super) typed_mixed_move: Option<UnitValueDeliveryFact>,
    pub(super) guard: Option<UnitExpressionId>,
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
    /// Authenticated authored condition, only on the exact nonmixed comparison.
    pub fn guard(&self) -> Option<UnitExpressionId> {
        self.guard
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
    /// Actual typed delivery for a mixed pair's unique normal backing move.
    pub fn mixed_owner_delivery(&self) -> Option<&UnitValueDeliveryFact> {
        self.typed_mixed_move.as_ref()
    }

    /// The original upstream, carrier source and outer loans for each operand.
    pub fn chains(&self) -> Option<&[[UnitLoanFact; 3]; 2]> {
        match &self.early.chains {
            Chains::RangePair(chains) => Some(chains),
            Chains::ListRange(_) => None,
        }
    }

    /// A plain returned List borrow followed by an independent Range carrier.
    pub fn mixed_chains(&self) -> Option<(&[UnitLoanFact; 2], &[UnitLoanFact; 3])> {
        match &self.early.chains {
            Chains::ListRange(chains) => Some((&chains.list, &chains.range)),
            Chains::RangePair(_) => None,
        }
    }
}
