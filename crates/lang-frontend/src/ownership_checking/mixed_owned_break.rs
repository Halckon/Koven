//! A sealed exact three-path named-provider continuation.
use super::UnitDropFact;
use crate::{
    name_resolution::{DeclarationId, UnitSymbolId},
    type_checking::{UnitExpressionId, UnitStatementId},
};

/// Exact mixed owned closure formed on a named sequential provider's first Break.
/// The zero path keeps the original thin holder; no repeat path is authorized.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitMixedOwnedBreak {
    pub(crate) scope: UnitStatementId,
    pub(crate) provider: UnitStatementId,
    pub(crate) body: UnitStatementId,
    pub(crate) element: UnitSymbolId,
    pub(crate) source: UnitSymbolId,
    pub(crate) initial: UnitExpressionId,
    pub(crate) holder: UnitSymbolId,
    pub(crate) assignment: UnitExpressionId,
    pub(crate) taken: UnitExpressionId,
    pub(crate) selection: UnitExpressionId,
    pub(crate) condition: UnitExpressionId,
    pub(crate) producers: [UnitExpressionId; 2],
    pub(crate) factory: (DeclarationId, UnitExpressionId),
    pub(crate) wrapper: UnitExpressionId,
    pub(crate) bindings: [UnitSymbolId; 3],
    pub(crate) terminal: UnitExpressionId,
    pub(crate) drops: [UnitDropFact; 4],
}

impl UnitMixedOwnedBreak {
    /// Source-qualified function body holding the three exclusive paths.
    pub fn scope(&self) -> UnitStatementId {
        self.scope
    }
    /// Typed provider statement, its body, named flag and borrowed source.
    pub fn provider(&self) -> (UnitStatementId, UnitStatementId, UnitSymbolId, UnitSymbolId) {
        (self.provider, self.body, self.element, self.source)
    }
    /// Qualified initial formation, mutable holder, assignment and Break.
    pub fn holder(
        &self,
    ) -> (
        UnitExpressionId,
        UnitSymbolId,
        UnitExpressionId,
        UnitExpressionId,
    ) {
        (self.initial, self.holder, self.assignment, self.taken)
    }
    /// Qualified condition and split.
    pub fn selection(&self) -> (UnitExpressionId, UnitExpressionId) {
        (self.selection, self.condition)
    }
    /// Actual List-closure expression and actual direct factory call.
    pub fn producers(&self) -> [UnitExpressionId; 2] {
        self.producers
    }
    /// Unique factory declaration and returned capture-free leaf.
    pub fn factory(&self) -> (DeclarationId, UnitExpressionId) {
        self.factory
    }
    /// Wrapper formation and final holder call.
    pub fn terminal(&self) -> (UnitExpressionId, UnitExpressionId) {
        (self.wrapper, self.terminal)
    }
    /// List owner, mixed child binding and move-only wrapper binding.
    pub fn bindings(&self) -> [UnitSymbolId; 3] {
        self.bindings
    }
    /// True old-f, false unselected List and old-f, and terminal f rows.
    pub fn drops(&self) -> [UnitDropFact; 4] {
        self.drops
    }
}
