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
    // The exact peer retirement on each authored edge, in natural/continue order.
    peer_retirements: Option<[PlannerDropFact; 2]>,
}

impl PendingCleanupPair {
    #[cfg(test)]
    pub(super) fn observed_peer_retirements(&self) -> Option<[PlannerDropFact; 2]> {
        self.peer_retirements
    }

    pub(super) fn into_plan(
        self,
        watch: &Watch,
        checker: &Checker<'_>,
    ) -> Option<(
        UnitOwnershipDeferredFact,
        crate::ownership_checking::MixedLoopPlan,
    )> {
        use crate::ownership_checking::{MixedLoopPlan, MixedLoopTransfer};

        if (self.peer_retirements.is_some() != watch.peer.is_some())
            || self.natural.root != self.explicit.root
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
        let ordered_peer = match (self.peer_retirements, watch.peer.as_ref()) {
            (Some(rows), Some(peer))
                if watch.callback_retained && guard.role == TransferExit::Continue =>
            {
                let born = peer.value.as_ref()?;
                if born.symbol != peer.root
                    || born.declaration != peer.marker
                    || born.scope_depth != watch.frame
                    || peer.root == self.natural.root
                    || rows[0].point().into_unit(source) != self.natural.point
                    || rows[1].point().into_unit(source) != self.explicit.point
                {
                    return None;
                }
                Some((
                    peer.root,
                    peer.formation,
                    rows.map(|row| row.into_unit(source)),
                ))
            }
            (None, None) => None,
            _ => return None,
        };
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
                ordered_peer,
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
            || (watch.peer.is_none() && &backedge.values != unaffected)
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
        let natural_facts: Vec<_> = ordinary(natural).collect();
        let peer_retirements = if let Some(peer) = &watch.peer {
            let expected = peer.value.as_ref()?;
            let [actual] = unaffected.as_slice() else {
                return None;
            };
            if !watch.callback_retained
                || !transfer.post_edge_empty
                || !super::retained_callback::same_live_value(actual, expected)
                || expected.declaration.source_id() != split.retained.declaration.source_id()
                || expected.declaration.start() == split.retained.declaration.start()
                || (expected.declaration.start() < split.retained.declaration.start())
                    != peer.precedes_carrier
                || body_facts.iter().any(|fact| {
                    fact.target() == PlannerDropTarget::Named(peer.root)
                        && ![natural, explicit].contains(&fact.point())
                })
            {
                return None;
            }
            let [natural_peer] = natural_facts.as_slice() else {
                return None;
            };
            let [explicit_peer] = explicit_facts.as_slice() else {
                return None;
            };
            if [(natural, natural_peer), (explicit, explicit_peer)]
                .into_iter()
                .any(|(point, row)| {
                    *row != PlannerDropFact::new(
                        point,
                        PlannerDropTarget::Named(peer.root),
                        expected.origin,
                    )
                })
            {
                return None;
            }
            Some([*natural_peer, *explicit_peer])
        } else {
            None
        };
        let retire = |point: PlannerDropPoint, ordinary| PendingCarrierDrop {
            point: point.into_unit(checker.source_unit),
            root: watch.root,
            carrier_split: split.control,
            retained_arm: 1 - split.absent_arm,
            ordinary,
        };
        let natural = retire(natural, natural_facts);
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
            peer_retirements,
        })
    }
}
