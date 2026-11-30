//! Complete read-only scoped cleanup, separate from the flat Unit drop stream.
use crate::{
    name_resolution::UnitSymbolId, ownership_checking::UnitDropFact,
    type_checking::UnitExpressionId,
};

/// Two source-qualified callable retirements for one immediate conditional call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitComputedCalleeCleanup {
    call: UnitExpressionId,
    split: UnitExpressionId,
    arms: [UnitComputedCalleeArm; 2],
}

/// One concrete closure and its backing owner on a real continuing arm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnitComputedCalleeArm {
    formation: UnitExpressionId,
    source: UnitSymbolId,
    early: UnitDropFact,
    drop: UnitDropFact,
}

impl UnitComputedCalleeCleanup {
    pub(super) fn new(receipt: dataflow::drop_planner::computed_callee_cleanup::Receipt) -> Self {
        let [left, right] = receipt.arms;
        let arm = |(formation, source),
                   arm: dataflow::drop_planner::computed_callee_cleanup::Arm| {
            UnitComputedCalleeArm {
                formation,
                source,
                early: arm.early,
                drop: arm.at_return,
            }
        };
        Self {
            call: receipt.retirement.call,
            split: receipt.retirement.split,
            arms: [
                arm(receipt.retirement.arms[0], left),
                arm(receipt.retirement.arms[1], right),
            ],
        }
    }

    /// Original call and conditional callee, in the same source unit.
    pub const fn points(&self) -> (UnitExpressionId, UnitExpressionId) {
        (self.call, self.split)
    }

    /// Then and else continuations, each with its own concrete layout.
    pub const fn arms(&self) -> &[UnitComputedCalleeArm; 2] {
        &self.arms
    }
}

impl UnitComputedCalleeArm {
    /// Exact lambda formation and its single captured root.
    pub const fn identities(&self) -> (UnitExpressionId, UnitSymbolId) {
        (self.formation, self.source)
    }

    /// Original named backing drop and the scoped callable Drop at call return.
    pub const fn drops(&self) -> (UnitDropFact, UnitDropFact) {
        (self.early, self.drop)
    }
}

use super::dataflow;
