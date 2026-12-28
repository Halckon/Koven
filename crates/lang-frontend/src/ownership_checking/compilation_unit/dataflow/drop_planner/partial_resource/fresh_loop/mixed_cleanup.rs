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
    peer_retirements: Option<CheckedPeerExitPair<1>>,
    same_round_peers: Option<crate::ownership_checking::MixedLoopSameRoundPeers>,
}

/// Authenticate every ordinary lexical retirement in planner order. Each
/// observed row must match the watched root and origin at this exact exit.
pub(super) fn checked_peer_retirements<const N: usize>(
    point: PlannerDropPoint,
    facts: &[PlannerDropFact],
    expected: [(UnitSymbolId, Span); N],
) -> Option<[PlannerDropFact; N]> {
    let rows: [PlannerDropFact; N] = facts.try_into().ok()?;
    rows.iter()
        .zip(expected)
        .all(|(row, (root, origin))| {
            *row == PlannerDropFact::new(point, PlannerDropTarget::Named(root), origin)
        })
        .then_some(rows)
}

/// A peer's existing source declaration and retirement origin, carried
/// alongside the original planner records rather than inferred from SSA.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PeerRetirementKey {
    pub(super) root: UnitSymbolId,
    pub(super) formation: UnitExpressionId,
    pub(super) origin: Span,
}

/// Natural and authored explicit exits in that order; peer columns are in
/// actual destruction order. One peer can project to the old public plan.
/// Two peers keep their full source identities and both row arrays.
#[derive(Debug)]
pub(super) struct CheckedPeerExitPair<const N: usize> {
    keys: [PeerRetirementKey; N],
    rows: [[PlannerDropFact; N]; 2],
}

impl<const N: usize> CheckedPeerExitPair<N> {
    pub(super) fn authenticate(
        points: [PlannerDropPoint; 2],
        facts: [&[PlannerDropFact]; 2],
        keys: [PeerRetirementKey; N],
    ) -> Option<Self> {
        let expected = keys.map(|key| (key.root, key.origin));
        let [natural, explicit] = points;
        if !matches!(natural, PlannerDropPoint::AfterStatement(_))
            || !matches!(explicit, PlannerDropPoint::ControlTransfer(_))
        {
            return None;
        }
        Some(Self {
            keys,
            rows: [
                checked_peer_retirements(natural, facts[0], expected)?,
                checked_peer_retirements(explicit, facts[1], expected)?,
            ],
        })
    }

    #[cfg(test)]
    pub(super) fn planner_rows(&self) -> [[PlannerDropFact; N]; 2] {
        self.rows
    }

    pub(super) fn unit_rows(
        &self,
        source: crate::name_resolution::SourceUnitId,
    ) -> [[crate::ownership_checking::UnitDropFact; N]; 2] {
        self.rows.map(|rows| rows.map(|row| row.into_unit(source)))
    }
}

/// Common actual-edge authentication. This does not publish either the
/// conditional carrier or an order for its ordinary peer drops.
pub(super) struct AuthenticatedCleanupEdges {
    pub(super) split: SplitIdentity,
    pub(super) points: [PlannerDropPoint; 2],
    pub(super) facts: [Vec<PlannerDropFact>; 2],
}

impl AuthenticatedCleanupEdges {
    pub(super) fn observe(
        watch: &Watch,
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
        let backedge_matches = if let Some(outer) = &watch.outer {
            watch.peer.is_none()
                && watch.second_peer.is_none()
                && outer.matches_natural(backedge, unaffected)
        } else if let Some(outer) = &watch.composite_outer {
            let peer = watch.peer.as_ref()?.value.as_ref()?;
            outer.matches_exit(backedge)
                && outer.matches_unaffected(unaffected, peer)
                && !body_facts
                    .iter()
                    .any(|row| row.target() == PlannerDropTarget::Named(outer.root()))
        } else {
            backedge.values.is_empty() && (watch.peer.is_some() || &backedge.values == unaffected)
        };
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
            || !backedge_matches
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
        Some(Self {
            split,
            points: [natural, explicit],
            facts: [natural_facts, explicit_facts],
        })
    }
}

impl PendingCleanupPair {
    #[cfg(test)]
    pub(super) fn observed_peer_retirements(&self) -> Option<[PlannerDropFact; 2]> {
        self.peer_retirements
            .as_ref()
            .map(|pair| pair.rows.map(|[row]| row))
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

        if (self.peer_retirements.is_some() || self.same_round_peers.is_some())
            != watch.peer.is_some()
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
        let actions: [Vec<_>; 2] = [self.natural.ordinary, self.explicit.ordinary].map(|facts| {
            facts
                .into_iter()
                .map(|fact| fact.into_unit(source))
                .collect()
        });
        let moved = self.split.transferred;
        let ordered_peer = match (
            self.peer_retirements,
            watch.peer.as_ref(),
            self.same_round_peers.is_some(),
        ) {
            (Some(pair), Some(peer), false)
                if watch.callback_retained
                    && (guard.role == TransferExit::Continue
                        || (guard.role == TransferExit::Break
                            && watch.composite_outer.is_some())) =>
            {
                let [key] = pair.keys;
                let rows = pair.rows.map(|[row]| row);
                let born = peer.value.as_ref()?;
                if key.root != peer.root
                    || key.formation != peer.formation
                    || key.origin != born.origin
                    || born.symbol != peer.root
                    || born.declaration != peer.marker
                    || born.scope_depth != watch.frame
                    || peer.root == self.natural.root
                    || rows[0].point().into_unit(source) != self.natural.point
                    || rows[1].point().into_unit(source) != self.explicit.point
                {
                    return None;
                }
                Some((
                    key.root,
                    key.formation,
                    rows.map(|row| row.into_unit(source)),
                ))
            }
            (None, None, false) | (None, Some(_), true) => None,
            _ => return None,
        };
        let outer_pending = if let Some(outer) = &watch.outer {
            if ordered_peer.is_some()
                || self.same_round_peers.is_some()
                || watch.callback_retained
                || !match guard.role {
                    TransferExit::Continue | TransferExit::Break => {
                        actions.iter().all(Vec::is_empty)
                    }
                    TransferExit::Return => outer.return_rows().is_some_and(|rows| {
                        actions[0].is_empty() && actions[1] == rows.map(|row| row.into_unit(source))
                    }),
                }
            {
                return None;
            }
            outer.pending()?
        } else if let Some(outer) = &watch.composite_outer {
            if ordered_peer.is_none()
                || self.same_round_peers.is_some()
                || !watch.callback_retained
                || !matches!(guard.role, TransferExit::Continue | TransferExit::Break)
            {
                return None;
            }
            vec![outer.pending()]
        } else {
            Vec::new()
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
                same_round_peers: self.same_round_peers,
                outer_pending,
                nested_break: watch
                    .outer
                    .as_ref()
                    .and_then(|outer| outer.nested_receipt()),
                invariant_outer: Vec::new(),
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
        let unaffected = &split.unaffected;
        let edges =
            AuthenticatedCleanupEdges::observe(watch, split, backedge, body_facts, deferred)?;
        let same_round_peers = if watch.second_peer.is_some() {
            Some(watch.same_round_peers(checker, &edges, unaffected, body_facts)?)
        } else {
            None
        };
        let AuthenticatedCleanupEdges {
            split,
            points: [natural, explicit],
            facts: [natural_facts, explicit_facts],
        } = edges;
        let transfer = watch.observed.as_ref()?;
        let peer_retirements =
            if let Some(peer) = watch.peer.as_ref().filter(|_| same_round_peers.is_none()) {
                let expected = peer.value.as_ref()?;
                let edge_matches = if let Some(outer) = &watch.composite_outer {
                    !transfer.post_edge_empty && outer.matches_unaffected(unaffected, expected)
                } else {
                    transfer.post_edge_empty
                        && matches!(unaffected.as_slice(), [actual]
                        if super::retained_callback::same_live_value(actual, expected))
                };
                if !watch.callback_retained
                    || !edge_matches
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
                Some(CheckedPeerExitPair::authenticate(
                    [natural, explicit],
                    [&natural_facts, &explicit_facts],
                    [PeerRetirementKey {
                        root: peer.root,
                        formation: peer.formation,
                        origin: expected.origin,
                    }],
                )?)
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
            same_round_peers,
        })
    }
}
