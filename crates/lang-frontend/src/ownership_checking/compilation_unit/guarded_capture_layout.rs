//! Read-only layout evidence, issued only after a complete pair of guarded retirements.
use crate::{
    name_resolution::UnitSymbolId,
    type_checking::{UnitExpressionId, UnitStatementId},
};

/// Concrete child identities issued for a validated guarded wrapper.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitGuardedCaptureLayout {
    wrapper: UnitExpressionId,
    selected: UnitSymbolId,
    provider: (UnitStatementId, UnitSymbolId),
    children: [UnitExpressionId; 2],
}

impl UnitGuardedCaptureLayout {
    pub(super) fn new(
        wrapper: UnitExpressionId,
        selected: UnitSymbolId,
        provider: (UnitStatementId, UnitSymbolId),
        children: [UnitExpressionId; 2],
    ) -> Self {
        Self {
            wrapper,
            selected,
            provider,
            children,
        }
    }

    /// The common wrapper formation before backend arm specialization.
    pub const fn wrapper(&self) -> UnitExpressionId {
        self.wrapper
    }

    /// The captured local whose reaching callable differs between the two arms.
    pub const fn selected(&self) -> UnitSymbolId {
        self.selected
    }

    /// The exact statement and current element whose loan the shared arm captures.
    pub const fn provider(&self) -> (UnitStatementId, UnitSymbolId) {
        self.provider
    }

    /// Ordered guarded children: shared element capture, then capture-free.
    pub const fn children(&self) -> [UnitExpressionId; 2] {
        self.children
    }
}
