//! Sealed asymmetric single-prior tail: borrow through a view, or move directly.
use super::dataflow::drop_planner::conditional_alias_cleanup::PreviousPickReceipt;
use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::UnitDropFact,
    type_checking::{UnitExpressionId, UnitStatementId},
};

/// A verified cleanup plan for one prior closure with a borrowing or moving arm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitPreviousPickCleanup {
    scope: UnitStatementId,
    statements: [UnitStatementId; 3],
    prior: UnitExpressionId,
    wrapper: UnitExpressionId,
    split: UnitExpressionId,
    call: UnitExpressionId,
    symbols: [UnitSymbolId; 4],
    early: [Vec<UnitDropFact>; 2],
    terminal: UnitDropFact,
    choice: Option<UnitPreviousChoiceCleanup>,
}

impl UnitPreviousPickCleanup {
    pub(super) fn new(receipt: PreviousPickReceipt) -> Self {
        let site = receipt.site;
        let statement = |id| UnitStatementId::new(site.split.source_unit(), id);
        let choice = site
            .first
            .as_ref()
            .zip(receipt.first_rows.as_ref())
            .map(|(first, rows)| UnitPreviousChoiceCleanup {
                wrapper: site.next.formation,
                prior: site.previous,
                arms: rows.each_ref().map(|row| row.formation),
                backing: rows.each_ref().map(|row| row.selected.1),
                scope: statement(site.scope),
                statements: [site.initial, site.joined, site.terminal].map(statement),
                controls: [first.split, site.split],
                call: site.call,
                unselected: rows.each_ref().map(|row| row.unselected.1),
                pick: receipt.early[0][0].1,
                terminal: receipt.terminal.1,
            });
        Self {
            scope: statement(site.scope),
            statements: [site.initial, site.joined, site.terminal].map(statement),
            prior: site.prior.formation,
            wrapper: site.next.formation,
            split: site.split,
            call: site.call,
            symbols: [
                site.prior.source,
                site.previous,
                site.wrapper,
                site.destination,
            ],
            // Keep the authenticated rows, not local ordinals. Refine resolves
            // their exact post-aggregation ordinals in the original Unit.
            early: receipt
                .early
                .map(|rows| rows.into_iter().map(|(_, fact)| fact).collect()),
            terminal: receipt.terminal.1,
            choice,
        }
    }

    pub(in crate::ownership_checking) fn choice(&self) -> Option<&UnitPreviousChoiceCleanup> {
        self.choice.as_ref()
    }

    /// Lexical scope that owns the entire selected-closure transaction.
    pub const fn scope(&self) -> UnitStatementId {
        self.scope
    }
    /// Initial declaration, conditional binding, and terminal call statement.
    pub const fn statements(&self) -> [UnitStatementId; 3] {
        self.statements
    }
    /// Prior concrete closure and borrowing wrapper formation, respectively.
    pub const fn formations(&self) -> (UnitExpressionId, UnitExpressionId) {
        (self.prior, self.wrapper)
    }
    /// Conditional split and the terminal call expression.
    pub const fn points(&self) -> (UnitExpressionId, UnitExpressionId) {
        (self.split, self.call)
    }
    /// Original List, prior closure, wrapper closure, and final destination.
    pub const fn symbols(&self) -> [UnitSymbolId; 4] {
        self.symbols
    }
    /// Original branch-exit drops by arm, followed by the terminal destination drop.
    pub const fn drops(&self) -> (&[Vec<UnitDropFact>; 2], UnitDropFact) {
        (&self.early, self.terminal)
    }
}

/// Sealed cleanup authority for two first-choice callable layouts and a later borrow-or-move split.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitPreviousChoiceCleanup {
    wrapper: UnitExpressionId,
    prior: UnitSymbolId,
    arms: [UnitExpressionId; 2],
    backing: [UnitDropFact; 2],
    scope: UnitStatementId,
    statements: [UnitStatementId; 3],
    controls: [UnitExpressionId; 2],
    call: UnitExpressionId,
    unselected: [UnitDropFact; 2],
    pick: UnitDropFact,
    terminal: UnitDropFact,
}

impl UnitPreviousChoiceCleanup {
    /// Borrowing wrapper formation.
    pub const fn wrapper(&self) -> UnitExpressionId {
        self.wrapper
    }
    /// The original named callable.
    pub const fn prior(&self) -> UnitSymbolId {
        self.prior
    }
    /// The first split’s two concrete formations.
    pub const fn arms(&self) -> [UnitExpressionId; 2] {
        self.arms
    }
    /// Selected backing drops deferred until the terminal call.
    pub const fn backing(&self) -> [UnitDropFact; 2] {
        self.backing
    }
    /// The exact containing lexical scope.
    pub const fn scope(&self) -> UnitStatementId {
        self.scope
    }
    /// The three statements in source order.
    pub const fn statements(&self) -> [UnitStatementId; 3] {
        self.statements
    }
    /// The actual first and second selectors.
    pub const fn controls(&self) -> [UnitExpressionId; 2] {
        self.controls
    }
    /// The terminal callable invocation.
    pub const fn call(&self) -> UnitExpressionId {
        self.call
    }
    /// The unused sources retired at their original branch exits.
    pub const fn unselected(&self) -> [UnitDropFact; 2] {
        self.unselected
    }
    /// The original true-only prior drop, handled after the wrapper returns.
    pub const fn pick(&self) -> UnitDropFact {
        self.pick
    }
    /// The original final environment drop.
    pub const fn terminal(&self) -> UnitDropFact {
        self.terminal
    }
}
