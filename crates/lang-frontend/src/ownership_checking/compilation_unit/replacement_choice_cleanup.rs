//! The two actual acquired closures and the original replacement's teardown anchors.
use super::dataflow::drop_planner::replacement_choice::Receipt;
use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropFact, UnitIterationCleanupAction},
    type_checking::{UnitExpressionId, UnitStatementId},
};

/// Sealed exact two-branch replacement. The closures never require a common physical type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitReplacementChoiceCleanup {
    scope: UnitStatementId,
    statements: [UnitStatementId; 3],
    root: UnitSymbolId,
    assignment: UnitExpressionId,
    rhs: UnitExpressionId,
    final_call: UnitExpressionId,
    old_formation: (UnitExpressionId, UnitSymbolId),
    branches: [(
        UnitExpressionId,
        UnitExpressionId,
        UnitExpressionId,
        UnitSymbolId,
    ); 2],
    old: [UnitDropFact; 2],
    exits: [[UnitDropFact; 2]; 2],
    final_environment: UnitDropFact,
    actions: [[UnitIterationCleanupAction; 3]; 2],
}
impl UnitReplacementChoiceCleanup {
    pub(super) fn new(receipt: Receipt) -> Self {
        let site = receipt.witness.site;
        let statement = |id| UnitStatementId::new(site.rhs.source_unit(), id);
        Self {
            scope: statement(site.scope),
            statements: site.statements.map(statement),
            root: site.root,
            assignment: site.assignment,
            rhs: site.rhs,
            final_call: site.final_call,
            old_formation: (site.old.formation, site.old.source),
            branches: site.arms.map(|arm| {
                (
                    arm.old_call,
                    arm.result,
                    arm.replacement.formation,
                    arm.replacement.source,
                )
            }),
            old: receipt.old,
            exits: receipt.exits,
            final_environment: receipt.final_environment,
            actions: receipt.scoped,
        }
    }
    /// The validated local sequence.
    pub const fn scope(&self) -> UnitStatementId {
        self.scope
    }
    /// Original initializer, assignment and last call statements.
    pub const fn statements(&self) -> [UnitStatementId; 3] {
        self.statements
    }
    /// Original shared binding, assignment, selector and returned call.
    pub const fn points(
        &self,
    ) -> (
        UnitSymbolId,
        UnitExpressionId,
        UnitExpressionId,
        UnitExpressionId,
    ) {
        (self.root, self.assignment, self.rhs, self.final_call)
    }
    /// The original old concrete environment and its source.
    pub const fn old_formation(&self) -> (UnitExpressionId, UnitSymbolId) {
        self.old_formation
    }
    /// Each original old invocation, result move, new formation and captured source.
    pub const fn branches(
        &self,
    ) -> [(
        UnitExpressionId,
        UnitExpressionId,
        UnitExpressionId,
        UnitSymbolId,
    ); 2] {
        self.branches
    }
    /// Existing ordered old environment/source rows.
    pub const fn old(&self) -> &[UnitDropFact; 2] {
        &self.old
    }
    /// The raw branch rows, only the selected row is relocated.
    pub const fn exits(&self) -> &[[UnitDropFact; 2]; 2] {
        &self.exits
    }
    /// The sole new environment row.
    pub const fn final_environment(&self) -> UnitDropFact {
        self.final_environment
    }
    /// Genuine selected loan end followed by environment and relocated source drop on each path.
    pub const fn actions(&self) -> &[[UnitIterationCleanupAction; 3]; 2] {
        &self.actions
    }
}
