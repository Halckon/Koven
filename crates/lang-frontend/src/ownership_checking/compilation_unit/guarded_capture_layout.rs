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
    owner: UnitSymbolId,
    control: UnitExpressionId,
    call: UnitExpressionId,
    jump: UnitExpressionId,
    provider: (UnitStatementId, UnitSymbolId),
    children: [UnitExpressionId; 2],
}

impl UnitGuardedCaptureLayout {
    pub(super) fn new(
        wrapper: UnitExpressionId,
        selected: UnitSymbolId,
        owner: UnitSymbolId,
        points: [UnitExpressionId; 3],
        provider: (UnitStatementId, UnitSymbolId),
        children: [UnitExpressionId; 2],
    ) -> Self {
        Self {
            wrapper,
            selected,
            owner,
            control: points[0],
            call: points[1],
            jump: points[2],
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

    /// Wrapper owner retired at the normal call-return edge.
    pub const fn owner(&self) -> UnitSymbolId {
        self.owner
    }

    /// Original if, successful wrapper call, and unconditional break, in execution order.
    pub const fn points(&self) -> [UnitExpressionId; 3] {
        [self.control, self.call, self.jump]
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
