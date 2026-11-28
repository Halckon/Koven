//! The singleton receiver is distinct from an imported borrowed Reader. Only
//! the exact same-point mixed group can authorize its asymmetric early end.
use super::*;

pub(super) struct SingletonRetirement<'a> {
    pub receiver: &'a UnitReceiverOwnershipFact,
}

impl DropPlanner<'_, '_> {
    pub(super) fn seal_singleton_borrow_prefix<'rows>(
        &self,
        outer: UnitExpressionId,
        operand: UnitExpressionId,
        control: ExpressionId,
        exit: UnitExpressionId,
        normal: &UnitBorrowCallTransportFact,
        actions: &[(usize, &'rows Action)],
    ) -> Option<SingletonRetirement<'rows>> {
        use crate::ownership_checking::{UnitDropPoint, UnitDropTarget};
        let site = self.checker.singleton_borrow_prefix(outer, operand)?;
        let descriptor = self.checker.typed.call(outer)?;
        if !self.is_named_singleton_prefix(descriptor, outer)
            || self.checker.unit_expression(site.exit) != exit
            || site.control != control
        {
            return None;
        }
        let typed = descriptor.receiver()?;
        let [
            (child_at, Action::EndCallLoan(child)),
            (source_at, Action::EndCallLoan(source)),
            (rc_at, Action::EndCallLoan(rc)),
            (receiver_at, Action::EndReceiverLoan(receiver)),
            (rd_at, Action::Drop(rc_drop)),
            (ld_at, Action::Drop(list_drop)),
        ] = actions
        else {
            return None;
        };
        let [normal_child, normal_source] = normal.ended_loans();
        let place = |target: &UnitLoanTarget| matches!(target, UnitLoanTarget::Place(p) if p.is_root() && p.root() == site.root);
        let point = UnitDropPoint::ControlTransfer(exit);
        (child == normal_child
            && source == normal_source
            && normal.member_receiver().is_none()
            && normal.member_scalar().is_none()
            && child.call() == outer
            && child.argument() == site.operand
            && source.call() == site.operand
            && source.argument().source_unit() == outer.source_unit()
            && place(child.target())
            && place(source.target())
            && [*child_at, *source_at, *rc_at, *receiver_at, *rd_at, *ld_at]
                .windows(2)
                .all(|w| w[0] < w[1])
            && [child, source, rc]
                .into_iter()
                .all(|row| row.kind() == LoanKind::Shared)
            && rc.call() == outer
            && rc.argument() == site.factory
            && rc.target() == &UnitLoanTarget::Temporary(site.factory)
            && receiver.call() == outer
            && receiver.source() == typed.origin()
            && receiver.receiver_type() == typed.ty()
            && receiver.target() == &UnitReceiverOwnershipTarget::Temporary(site.receiver)
            && receiver.kind() == UnitReceiverOwnershipKind::SharedLoan
            && !receiver.is_receiver_reservation()
            && receiver.activation_point().is_none()
            && rc_drop.target() == UnitDropTarget::Temporary(site.factory)
            && list_drop.target() == UnitDropTarget::Named(site.root)
            && [rc_drop, list_drop]
                .into_iter()
                .all(|d| d.point() == point && !d.is_conditional_temporary()))
        .then_some(SingletonRetirement { receiver })
    }
}
