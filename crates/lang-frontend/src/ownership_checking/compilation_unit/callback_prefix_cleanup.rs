//! Read-only successful ordinary Unit cleanup for a conditionally formed callback argument.
use super::dataflow::drop_planner::callback_prefix_cleanup::{Receipt, Terminal};
use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropFact, UnitIterationCleanupAction, UnitLoanFact},
    type_checking::UnitExpressionId,
};

/// Two concrete callback alternatives of one direct call, without a merged callable owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitCallbackCleanup {
    call: UnitExpressionId,
    split: UnitExpressionId,
    first: UnitExpressionId,
    scalar: UnitExpressionId,
    exit: Option<UnitExpressionId>,
    arms: [(UnitExpressionId, UnitSymbolId); 2],
    view: UnitLoanFact,
    branch_exits: [[UnitDropFact; 2]; 2],
    normal: UnitCallbackTerminal,
    early: Option<UnitCallbackTerminal>,
}

/// Replacement for one actual flat temporary drop at a terminal point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitCallbackTerminal {
    flat: UnitDropFact,
    actions: [[UnitIterationCleanupAction; 4]; 2],
}

impl UnitCallbackCleanup {
    pub(super) fn new(receipt: Receipt) -> Self {
        let terminal = |item: Terminal| UnitCallbackTerminal {
            flat: item.flat_temporary,
            actions: item.arms,
        };
        Self {
            call: receipt.witness.call,
            split: receipt.witness.split,
            first: receipt.witness.first,
            scalar: receipt.witness.scalar,
            exit: receipt.witness.exit,
            arms: receipt.witness.arms.map(|arm| (arm.formation, arm.source)),
            view: receipt.witness.loan,
            branch_exits: receipt.branch_exits,
            normal: terminal(receipt.normal),
            early: receipt.early.map(terminal),
        }
    }

    /// Direct call, selecting conditional, first argument, scalar operand, optional bare return.
    pub const fn points(
        &self,
    ) -> (
        UnitExpressionId,
        UnitExpressionId,
        UnitExpressionId,
        UnitExpressionId,
        Option<UnitExpressionId>,
    ) {
        (self.call, self.split, self.first, self.scalar, self.exit)
    }

    /// Source-qualified formation and backing identity, then before else.
    pub const fn arms(&self) -> [(UnitExpressionId, UnitSymbolId); 2] {
        self.arms
    }

    /// The original synchronous shared loan of the first temporary argument.
    pub const fn view(&self) -> &UnitLoanFact {
        &self.view
    }

    /// Both original concrete backing drop rows on each branch exit, in original order.
    pub const fn branch_exits(&self) -> &[[UnitDropFact; 2]; 2] {
        &self.branch_exits
    }

    /// Physical cleanup at completed call and, when present, the bare return.
    pub const fn terminals(&self) -> (&UnitCallbackTerminal, Option<&UnitCallbackTerminal>) {
        (&self.normal, self.early.as_ref())
    }
}

impl UnitCallbackTerminal {
    /// Generic temporary row that the scoped alternatives replace on this exit.
    pub const fn flat_drop(&self) -> UnitDropFact {
        self.flat
    }

    /// Real borrow end, capture end, environment drop, and backing drop, for each arm.
    pub const fn actions(&self) -> &[[UnitIterationCleanupAction; 4]; 2] {
        &self.actions
    }
}
