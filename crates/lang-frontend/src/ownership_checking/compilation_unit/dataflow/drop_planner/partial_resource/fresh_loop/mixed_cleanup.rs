//! A conditional cleanup obligation is not an ordinary planner drop fact.
use super::*;
use crate::ownership_checking::UnitDropPoint;

#[derive(Debug)]
pub(super) struct PendingCarrierDrop {
    pub(super) point: UnitDropPoint,
    pub(super) root: UnitSymbolId,
    pub(super) carrier_split: UnitExpressionId,
    pub(super) retained_arm: usize,
    // Ordinary actions at this point are preserved in their planner order.
    pub(super) ordinary: Vec<PlannerDropFact>,
}

#[derive(Debug)]
pub(super) struct PendingCleanupPair {
    pub(super) split: SplitIdentity,
    pub(super) transfer_guard: GuardedTransfer,
    pub(super) natural: PendingCarrierDrop,
    pub(super) explicit: PendingCarrierDrop,
}

impl PendingCleanupPair {
    pub(super) fn into_plan(
        self,
        watch: &Watch,
        checker: &Checker<'_>,
    ) -> Option<(
        UnitOwnershipDeferredFact,
        crate::ownership_checking::MixedLoopPlan,
    )> {
        use crate::ownership_checking::{MixedLoopPlan, MixedLoopTransfer};

        if self.natural.root != self.explicit.root
            || self.natural.carrier_split != self.explicit.carrier_split
            || self.natural.retained_arm != self.explicit.retained_arm
        {
            return None;
        }
        let source = checker.source_unit;
        let qualifier = |stmt| UnitStatementId::new(source, stmt);
        let guard = self.transfer_guard;
        let transfer = match guard.role {
            TransferExit::Continue => MixedLoopTransfer::Continue,
            TransferExit::Break => MixedLoopTransfer::Break,
            TransferExit::Return => MixedLoopTransfer::Return,
        };
        // Carry the real planner rows in their existing sequence; the inserted
        // carrier cleanup itself is still an obligation, not a UnitDropFact.
        let actions = [self.natural.ordinary, self.explicit.ordinary].map(|facts| {
            facts
                .into_iter()
                .map(|fact| fact.into_unit(source))
                .collect()
        });
        let moved = self.split.transferred;
        Some((
            UnitOwnershipDeferredFact::new(
                watch.control,
                OwnershipDeferredReason::ResourceLifetime,
            ),
            MixedLoopPlan {
                caller: watch.callable,
                loop_scope: (
                    qualifier(watch.statement),
                    watch.condition,
                    qualifier(watch.body),
                ),
                split: (self.natural.carrier_split, self.natural.retained_arm),
                generation: (
                    self.natural.root,
                    watch.formed,
                    self.split.retained.origin,
                    watch.resource,
                ),
                move_call: (moved.call, moved.argument, moved.free_declaration()?),
                guard: (guard.control, guard.condition, guard.arm, guard.jump),
                transfer,
                points: [self.natural.point, self.explicit.point],
                actions,
                retained_callback: if watch.callback_retained {
                    Some(watch.callback.as_ref()?.receipt.clone())
                } else {
                    None
                },
            },
        ))
    }

    pub(super) fn seal(
        watch: &Watch,
        checker: &Checker<'_>,
        split: &PartialResourceEdges,
        backedge: &ValueState,
        body_facts: &[PlannerDropFact],
        deferred: &[UnitOwnershipDeferredFact],
    ) -> Option<Self> {
        let transfer = watch.observed.as_ref()?;
        let natural = PlannerDropPoint::AfterStatement(watch.body);
        let explicit = PlannerDropPoint::ControlTransfer(transfer.guard.jump.expression());
        let marker = UnitOwnershipDeferredFact::new(
            watch.control,
            OwnershipDeferredReason::ResourceLifetime,
        );
        let unaffected = &split.unaffected;
        let split = SplitIdentity::from(split);
        if watch.ambiguous_transfer
            || !watch.saw_transfer
            || watch.expected != Some(transfer.guard)
            || transfer.split != split
            || split.control != watch.control
            || split.retained.symbol != watch.root
            || split.retained.scope_depth != watch.frame
            || split.absent_arm > 1
            || !transfer.settled_without_owner
            || transfer.ordinary_root_drops != 0
            || !settled(backedge)
            || !backedge.values.is_empty()
            || &backedge.values != unaffected
            || body_facts.iter().any(|fact| {
                fact.target() == PlannerDropTarget::Named(watch.root)
                    || matches!(
                        fact.point(),
                        PlannerDropPoint::ControlTransfer(_) if fact.point() != explicit
                    )
            })
            || deferred.iter().filter(|&&fact| fact == marker).count() != 1
        {
            return None;
        }
        let ordinary = |point| {
            body_facts
                .iter()
                .copied()
                .filter(move |fact| fact.point() == point)
        };
        let explicit_facts: Vec<_> = ordinary(explicit).collect();
        // Reconcile the local transfer callback's action slice with the
        // loop-body action stream; it may neither add nor lose an action.
        if explicit_facts.as_slice() != transfer.ordinary_at_point.as_deref()? {
            return None;
        }
        let retire = |point: PlannerDropPoint, ordinary| PendingCarrierDrop {
            point: point.into_unit(checker.source_unit),
            root: watch.root,
            carrier_split: split.control,
            retained_arm: 1 - split.absent_arm,
            ordinary,
        };
        let natural = retire(natural, ordinary(natural).collect());
        let explicit = retire(explicit, explicit_facts);

        // In ordinary state the root was intersected away at the move/retain
        // join. A Named(root) drop here would target an already-moved value on
        // one predecessor. Only SSA can resolve this to the checked carrier
        // and discharge it once before each verified continuation.
        Some(Self {
            split,
            transfer_guard: transfer.guard,
            natural,
            explicit,
        })
    }
}
