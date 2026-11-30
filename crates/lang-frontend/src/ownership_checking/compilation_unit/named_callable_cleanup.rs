//! Sealed selected-callee cleanup produced by successful ordinary ownership analysis.
use super::dataflow;
use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropFact, UnitIterationCleanupAction},
    type_checking::UnitExpressionId,
};

/// A named conditional callee with one conditional scalar operand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitNamedCallableCleanup {
    call: UnitExpressionId,
    split: UnitExpressionId,
    argument: UnitExpressionId,
    exit: Option<UnitExpressionId>,
    arms: [UnitNamedCallableArm; 2],
}

/// One selected environment, its backing, and cleanup on the actual terminal edges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitNamedCallableArm {
    binding: UnitSymbolId,
    formation: UnitExpressionId,
    source: UnitSymbolId,
    stale_backing: UnitDropFact,
    normal: [UnitIterationCleanupAction; 3],
    transfer: Option<[UnitIterationCleanupAction; 3]>,
}

impl UnitNamedCallableCleanup {
    pub(super) fn new(receipt: dataflow::drop_planner::named_callable_cleanup::Receipt) -> Self {
        let [left, right] = receipt.arms;
        let [left_id, right_id] = receipt.witness.arms;
        let arm = |identity: dataflow::named_callable_prefix::Arm,
                   plan: dataflow::drop_planner::named_callable_cleanup::Arm| {
            UnitNamedCallableArm {
                binding: identity.binding,
                formation: identity.formation,
                source: identity.source,
                stale_backing: plan.stale_backing,
                normal: plan.at_return,
                transfer: plan.at_transfer,
            }
        };
        Self {
            call: receipt.witness.call,
            split: receipt.witness.split,
            argument: receipt.witness.argument,
            exit: receipt.witness.exit,
            arms: [arm(left_id, left), arm(right_id, right)],
        }
    }

    /// Call, selecting conditional, argument, and optional bare return respectively.
    pub const fn points(
        &self,
    ) -> (
        UnitExpressionId,
        UnitExpressionId,
        UnitExpressionId,
        Option<UnitExpressionId>,
    ) {
        (self.call, self.split, self.argument, self.exit)
    }

    /// The original then/else arms, in that order.
    pub const fn arms(&self) -> &[UnitNamedCallableArm; 2] {
        &self.arms
    }
}

impl UnitNamedCallableArm {
    /// Named environment, physical formation, and borrowed source respectively.
    pub const fn identities(&self) -> (UnitSymbolId, UnitExpressionId, UnitSymbolId) {
        (self.binding, self.formation, self.source)
    }

    /// Exact flat backing row replaced by the actual exit-local drops.
    pub const fn stale_backing(&self) -> UnitDropFact {
        self.stale_backing
    }

    /// End and drops at normal return and optional control transfer, respectively.
    pub const fn actions(
        &self,
    ) -> (
        &[UnitIterationCleanupAction; 3],
        Option<&[UnitIterationCleanupAction; 3]>,
    ) {
        (&self.normal, self.transfer.as_ref())
    }
}
