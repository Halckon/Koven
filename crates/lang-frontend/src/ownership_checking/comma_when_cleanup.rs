//! Sealed source-qualified comma-when terminal cleanup.
use super::UnitDropFact;
use crate::{
    name_resolution::UnitSymbolId,
    type_checking::{UnitExpressionId, UnitStatementId},
};

/// Exact source-bound dispatch and cleanup for a guarded comma-when callable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitCommaWhenCleanup {
    scope: UnitStatementId,
    statements: [UnitStatementId; 3],
    selectors: [UnitExpressionId; 2],
    call: UnitExpressionId,
    old: UnitSymbolId,
    terminal: UnitDropFact,
    paths: [UnitCommaWhenPath; 3],
}

/// One actual reaching closure, its backing, and the earlier teardown rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitCommaWhenPath {
    formation: UnitExpressionId,
    backing: UnitSymbolId,
    early: Vec<UnitDropFact>,
}

impl UnitCommaWhenCleanup {
    pub(in crate::ownership_checking) fn new(
        scope: UnitStatementId,
        statements: [UnitStatementId; 3],
        selectors: [UnitExpressionId; 2],
        call: UnitExpressionId,
        old: UnitSymbolId,
        terminal: UnitDropFact,
        paths: [(UnitExpressionId, UnitSymbolId, Vec<UnitDropFact>); 3],
    ) -> Self {
        Self {
            scope,
            statements,
            selectors,
            call,
            old,
            terminal,
            paths: paths.map(|(formation, backing, early)| UnitCommaWhenPath {
                formation,
                backing,
                early,
            }),
        }
    }

    /// Exact enclosing lexical scope.
    pub fn scope(&self) -> UnitStatementId {
        self.scope
    }
    /// Three statements in source order.
    pub fn statements(&self) -> [UnitStatementId; 3] {
        self.statements
    }
    /// First selector and source-qualified later gate.
    pub fn selectors(&self) -> [UnitExpressionId; 2] {
        self.selectors
    }
    /// Actual normal Unit-returning terminal call.
    pub fn call(&self) -> UnitExpressionId {
        self.call
    }
    /// Original mutable closure binder.
    pub fn old(&self) -> UnitSymbolId {
        self.old
    }
    /// Real ordinary terminal drop of the merged destination.
    pub fn terminal(&self) -> UnitDropFact {
        self.terminal
    }
    /// First-hit, gate-hit, and gate-miss in that order.
    pub fn paths(&self) -> &[UnitCommaWhenPath; 3] {
        &self.paths
    }
}
impl UnitCommaWhenPath {
    /// The reached concrete callable formation.
    pub fn formation(&self) -> UnitExpressionId {
        self.formation
    }
    /// The actual selected owner retired after the callable; no flat ordinal.
    pub fn backing(&self) -> UnitSymbolId {
        self.backing
    }
    /// Original authorized cleanup rows reached prior to the invocation.
    pub fn early(&self) -> &[UnitDropFact] {
        &self.early
    }
}
