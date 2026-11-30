//! Sealed ordinary ownership for one exact local mixed callable continuation.
use super::UnitDropFact;
use crate::{
    name_resolution::{DeclarationId, UnitSymbolId},
    type_checking::{UnitExpressionId, UnitStatementId},
};

/// Authenticated per-predecessor ownership and ordered cleanup for an exact wrapper.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitMixedOwnedWrapper {
    pub(super) scope: UnitStatementId,
    pub(super) statements: [UnitStatementId; 4],
    pub(super) condition: UnitExpressionId,
    pub(super) selection: UnitExpressionId,
    pub(super) producers: [UnitExpressionId; 2],
    pub(super) factory: (DeclarationId, UnitExpressionId),
    pub(super) wrapper: UnitExpressionId,
    pub(super) call: UnitExpressionId,
    pub(super) bindings: [UnitSymbolId; 3],
    pub(super) drops: [UnitDropFact; 3],
}

impl UnitMixedOwnedWrapper {
    /// True and false arms select different concrete result layouts, in that order.
    pub fn producers(&self) -> [UnitExpressionId; 2] {
        self.producers
    }
    /// Actual direct declaration target and capture-free returned lambda.
    pub fn factory(&self) -> (DeclarationId, UnitExpressionId) {
        self.factory
    }
    /// Source-qualified root and its four actual lexical statements in order.
    pub fn statements(&self) -> (UnitStatementId, [UnitStatementId; 4]) {
        (self.scope, self.statements)
    }
    /// Real control expression and its typed Boolean condition.
    pub fn selection(&self) -> (UnitExpressionId, UnitExpressionId) {
        (self.selection, self.condition)
    }
    /// Owning wrapper formation and its unique normal invocation.
    pub fn terminal(&self) -> (UnitExpressionId, UnitExpressionId) {
        (self.wrapper, self.call)
    }
    /// Actual List, mixed child, and wrapper bindings in order.
    pub fn bindings(&self) -> [UnitSymbolId; 3] {
        self.bindings
    }
    /// False-arm List retirement, root captured-field obligation, then wrapper retirement.
    pub fn drops(&self) -> [UnitDropFact; 3] {
        self.drops
    }
}
