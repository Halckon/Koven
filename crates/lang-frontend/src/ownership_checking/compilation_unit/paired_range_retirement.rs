//! Simultaneous, source-qualified retirement of two inline Range call operands.
use super::{UnitDropPoint, UnitDropTarget, UnitLoanFact, UnitLoanTarget};
use crate::type_checking::UnitExpressionId;

#[derive(Debug)]
pub(in crate::ownership_checking) struct Terminal {
    pub point: UnitDropPoint,
    pub control: UnitExpressionId,
    pub children: [UnitLoanFact; 2],
}

/// Both argument dependencies were present on both actual terminal edges.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairedRangeRetirement {
    mixed: bool,
    outer: UnitExpressionId,
    control: UnitExpressionId,
    exit: UnitExpressionId,
    children: [UnitLoanFact; 2],
}

impl PairedRangeRetirement {
    /// The synchronous consumer targeted by both terminal observations.
    pub(in crate::ownership_checking) const fn outer(&self) -> UnitExpressionId {
        self.outer
    }
    /// The exact conditional supplying the final scalar argument.
    pub const fn control(&self) -> UnitExpressionId {
        self.control
    }
    /// The one bare return before the consumer is invoked.
    pub const fn exit(&self) -> UnitExpressionId {
        self.exit
    }
    /// The two actual outer operand loans in source evaluation order.
    pub const fn children(&self) -> &[UnitLoanFact; 2] {
        &self.children
    }

    /// True when the first member is an ordinary List borrow and only the second is Range.
    pub const fn is_mixed(&self) -> bool {
        self.mixed
    }

    pub(super) fn into_mixed(mut self) -> Self {
        self.mixed = true;
        self
    }

    pub(super) fn join(
        outer: UnitExpressionId,
        exit: UnitExpressionId,
        early: &Terminal,
        normal: &Terminal,
        drops: &[UnitDropTarget],
    ) -> Option<Self> {
        let [left, right] = &early.children;
        let (UnitLoanTarget::Place(left_root), UnitLoanTarget::Place(right_root)) =
            (left.target(), right.target())
        else {
            return None;
        };
        (early.point == UnitDropPoint::ControlTransfer(exit)
            && normal.point == UnitDropPoint::CallReturn(outer)
            && early.control == normal.control
            && early.children == normal.children
            && left_root.is_root()
            && right_root.is_root()
            && left_root != right_root
            && left.argument() != right.argument()
            && left.call() == outer
            && right.call() == outer
            && [exit, early.control, left.argument(), right.argument()]
                .iter()
                .all(|id| id.source_unit() == outer.source_unit())
            && drops
                == [
                    UnitDropTarget::Named(right_root.root()),
                    UnitDropTarget::Named(left_root.root()),
                ])
        .then(|| Self {
            mixed: false,
            outer,
            control: early.control,
            exit,
            children: early.children.clone(),
        })
    }
}
