//! Sealed branch-local continuation for a conditional immutable callable alias.
use super::dataflow::drop_planner::conditional_alias_cleanup::Receipt;
use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropFact, UnitIterationCleanupAction, UnitLoanFact},
    type_checking::{UnitExpressionId, UnitStatementId},
};

/// Exact ordinary Unit scope with two compatible continuations, not a common callable layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitConditionalAliasCleanup {
    scope: UnitStatementId,
    statements: [UnitStatementId; 3],
    split: UnitExpressionId,
    when_condition: Option<UnitExpressionId>,
    call: UnitExpressionId,
    initial: UnitSymbolId,
    chosen: UnitSymbolId,
    arms: [(UnitExpressionId, UnitSymbolId); 2],
    branch_exits: [[UnitDropFact; 2]; 2],
    view_end: Option<UnitLoanFact>,
    flat_chosen: UnitDropFact,
    actions: [[UnitIterationCleanupAction; 3]; 2],
}

impl UnitConditionalAliasCleanup {
    pub(super) fn new(receipt: Receipt) -> Self {
        let site = receipt.witness.site;
        let source = site.split.source_unit();
        let statement = |id| UnitStatementId::new(source, id);
        Self {
            scope: statement(site.scope),
            statements: site.statements.map(statement),
            split: site.split,
            when_condition: site.when_condition,
            call: site.call,
            initial: site.initial,
            chosen: site.chosen,
            arms: site.arms.map(|arm| (arm.formation, arm.source)),
            branch_exits: receipt.branch_exits,
            view_end: receipt.view_end,
            flat_chosen: receipt.flat_chosen,
            actions: receipt.arms,
        }
    }

    /// Whole exact block carrying this scope.
    pub const fn scope(&self) -> UnitStatementId {
        self.scope
    }

    /// Original immutable declaration, alias move, and terminal binding statements.
    pub const fn statements(&self) -> [UnitStatementId; 3] {
        self.statements
    }

    /// Selecting conditional and terminal chosen call respectively.
    pub const fn points(&self) -> (UnitExpressionId, UnitExpressionId) {
        (self.split, self.call)
    }

    /// Actual selector observed for the two-entry subjectless `when` continuation.
    pub const fn when_condition(&self) -> Option<UnitExpressionId> {
        self.when_condition
    }

    /// Actual original and moved-to callable names.
    pub const fn bindings(&self) -> (UnitSymbolId, UnitSymbolId) {
        (self.initial, self.chosen)
    }

    /// Two concrete formations and their owning sources in then/else order.
    pub const fn arms(&self) -> [(UnitExpressionId, UnitSymbolId); 2] {
        self.arms
    }

    /// Both original backing drops on each arm; only the selected one is relocated.
    pub const fn branch_exits(&self) -> &[[UnitDropFact; 2]; 2] {
        &self.branch_exits
    }

    /// The actual named-view loan ended before this terminal cleanup, if any.
    pub const fn view_end(&self) -> Option<&UnitLoanFact> {
        self.view_end.as_ref()
    }

    /// Actual ordinary named drop and exact guarded replacements.
    pub const fn terminal(&self) -> (UnitDropFact, &[[UnitIterationCleanupAction; 3]; 2]) {
        (self.flat_chosen, &self.actions)
    }
}
