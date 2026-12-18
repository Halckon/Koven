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
    statements: [UnitStatementId; 2],
    preformed: Option<[(UnitStatementId, UnitSymbolId); 2]>,
    alias_statement: Option<UnitStatementId>,
    prefix: Option<(UnitStatementId, UnitExpressionId)>,
    split: UnitExpressionId,
    when_condition: Option<UnitExpressionId>,
    call: UnitExpressionId,
    initial: UnitSymbolId,
    chosen: UnitSymbolId,
    arms: [(UnitExpressionId, UnitSymbolId); 2],
    branch_exits: [[UnitDropFact; 2]; 2],
    skipped_holders: Option<[UnitDropFact; 2]>,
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
            preformed: site
                .preformed
                .map(|pair| pair.map(|(id, holder)| (statement(id), holder))),
            alias_statement: site.alias.map(|(id, _)| statement(id)),
            prefix: site.prefix.map(|(id, call)| (statement(id), call)),
            split: site.split,
            when_condition: site.when_condition,
            call: site.call,
            initial: site.initial,
            chosen: site.chosen,
            arms: site.arms.map(|arm| (arm.formation, arm.source)),
            branch_exits: receipt.branch_exits,
            skipped_holders: receipt.skipped_holders,
            view_end: receipt.view_end,
            flat_chosen: receipt.flat_chosen,
            actions: receipt.arms,
        }
    }

    /// Whole exact block carrying this scope.
    pub const fn scope(&self) -> UnitStatementId {
        self.scope
    }

    /// Initial callable declaration and terminal invocation binding statements.
    pub const fn statements(&self) -> [UnitStatementId; 2] {
        self.statements
    }

    /// Actual alias move, absent for the original retained lexical variable.
    pub const fn alias_statement(&self) -> Option<UnitStatementId> {
        self.alias_statement
    }

    /// Prior direct invocation that retained the same chosen environment and both guarded capture witnesses.
    pub const fn prefix(&self) -> Option<(UnitStatementId, UnitExpressionId)> {
        self.prefix
    }

    /// Two prior immutable holder declarations, in the exact order evaluated.
    pub const fn preformed(&self) -> Option<[(UnitStatementId, UnitSymbolId); 2]> {
        self.preformed
    }

    /// All source statements in execution order.
    pub fn ordered_statements(&self) -> impl Iterator<Item = UnitStatementId> {
        let [first, terminal] = self.statements;
        self.preformed
            .into_iter()
            .flatten()
            .map(|(statement, _)| statement)
            .chain([first])
            .chain(self.alias_statement)
            .chain(self.prefix.map(|(statement, _)| statement))
            .chain([terminal])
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

    /// Exact original skipped holder rows before the respective backing roots.
    pub const fn skipped_holders(&self) -> Option<&[UnitDropFact; 2]> {
        self.skipped_holders.as_ref()
    }

    /// Actual backing rows: two exits for inline formations, or the unselected
    /// entry and selected exit for preformed holders. Only the latter root moves.
    pub const fn backing_drops(&self) -> &[[UnitDropFact; 2]; 2] {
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

/// Sealed exact two-level binary selection, with a terminal continuation on each leaf.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitNestedCallableCleanup {
    scope: UnitStatementId,
    statements: [UnitStatementId; 2],
    controls: [UnitExpressionId; 2],
    call: UnitExpressionId,
    binding: UnitSymbolId,
    formations: [(UnitExpressionId, UnitSymbolId); 3],
    branch_exits: [[UnitDropFact; 3]; 3],
    flat_binding: UnitDropFact,
    actions: [[UnitIterationCleanupAction; 3]; 3],
}

impl UnitNestedCallableCleanup {
    pub(super) fn new(
        receipt: super::dataflow::drop_planner::conditional_alias_cleanup::NestedReceipt,
    ) -> Self {
        let site = receipt.witness.site;
        let statement = |id| UnitStatementId::new(site.call.source_unit(), id);
        Self {
            scope: statement(site.scope),
            statements: site.statements.map(statement),
            controls: [site.outer, site.inner],
            call: site.call,
            binding: site.binding,
            formations: site.leaves.map(|leaf| (leaf.formation, leaf.source)),
            branch_exits: receipt.branch_exits,
            flat_binding: receipt.flat_binding,
            actions: receipt.leaves,
        }
    }
    /// The original scope.
    pub const fn scope(&self) -> UnitStatementId {
        self.scope
    }
    /// The immutable initializer and the terminal statement.
    pub const fn statements(&self) -> [UnitStatementId; 2] {
        self.statements
    }
    /// Outer control first, then its true branch's inner control.
    pub const fn controls(&self) -> [UnitExpressionId; 2] {
        self.controls
    }
    /// The real named closure holding the leaf and its one synchronous call.
    pub const fn terminal(&self) -> (UnitSymbolId, UnitExpressionId, UnitDropFact) {
        (self.binding, self.call, self.flat_binding)
    }
    /// Leaves are inner-true, inner-false, outer-false.
    pub const fn formations(&self) -> [(UnitExpressionId, UnitSymbolId); 3] {
        self.formations
    }
    /// The original ordered origin drops of each leaf.
    pub const fn branch_exits(&self) -> &[[UnitDropFact; 3]; 3] {
        &self.branch_exits
    }
    /// The exact selected capture, closure, and source cleanup on each leaf.
    pub const fn actions(&self) -> &[[UnitIterationCleanupAction; 3]; 3] {
        &self.actions
    }
}

/// Sealed branch-local owned capture and the destination environment's sole teardown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitOwnedConditionalAliasCleanup {
    scope: UnitStatementId,
    statements: [UnitStatementId; 3],
    idle_provider: Option<UnitStatementId>,
    split: UnitExpressionId,
    call: UnitExpressionId,
    initial: UnitSymbolId,
    destination: UnitSymbolId,
    captures: [(UnitExpressionId, usize, UnitSymbolId, crate::source::Span); 2],
    skipped: Option<[UnitDropFact; 2]>,
    terminal: UnitDropFact,
}

impl UnitOwnedConditionalAliasCleanup {
    pub(super) fn new(
        receipt: super::dataflow::drop_planner::conditional_alias_cleanup::OwnedReceipt,
    ) -> Self {
        let site = receipt.witness.site;
        let statement = |id| UnitStatementId::new(site.call.source_unit(), id);
        Self {
            scope: statement(site.scope),
            statements: [
                site.statements[0],
                site.alias
                    .map(|(id, _)| id)
                    .or(site.idle_provider)
                    .expect("owned continuation"),
                site.statements[1],
            ]
            .map(statement),
            idle_provider: site.idle_provider.map(statement),
            split: site.split,
            call: site.call,
            initial: site.initial,
            destination: site.chosen,
            captures: receipt
                .captures
                .map(|slot| (slot.formation, slot.field, slot.source, slot.origin)),
            skipped: receipt.skipped,
            terminal: receipt.terminal,
        }
    }

    /// The exact validated scope.
    pub const fn scope(&self) -> UnitStatementId {
        self.scope
    }
    /// Initial declaration, the actual alias transfer or idle provider, and the terminal declaration.
    pub const fn statements(&self) -> [UnitStatementId; 3] {
        self.statements
    }
    /// An ordinary read-only provider with a scalar marker body and no alias move.
    pub const fn idle_provider(&self) -> Option<UnitStatementId> {
        self.idle_provider
    }
    /// The source split and the direct destination call.
    pub const fn points(&self) -> (UnitExpressionId, UnitExpressionId) {
        (self.split, self.call)
    }
    /// The original binding and its actual move destination.
    pub const fn bindings(&self) -> (UnitSymbolId, UnitSymbolId) {
        (self.initial, self.destination)
    }
    /// The physical formation, capture ordinal, moved source and original root origin on each branch.
    pub const fn captures(
        &self,
    ) -> [(UnitExpressionId, usize, UnitSymbolId, crate::source::Span); 2] {
        self.captures
    }
    /// Each branch's original unselected drop and the sole destination drop.
    pub const fn drops(&self) -> (Option<[UnitDropFact; 2]>, UnitDropFact) {
        (self.skipped, self.terminal)
    }
}
