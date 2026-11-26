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
}

impl UnitPreviousPickCleanup {
    pub(super) fn new(receipt: PreviousPickReceipt) -> Self {
        let site = receipt.site;
        let statement = |id| UnitStatementId::new(site.split.source_unit(), id);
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
        }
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
