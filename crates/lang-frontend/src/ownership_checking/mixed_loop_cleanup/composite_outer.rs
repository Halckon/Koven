//! Only the sealed one-outer/younger-peer synchronous Continue or bare Break compound.
use super::*;

impl MixedLoopPlan {
    fn compound_identity(
        &self,
        root: UnitSymbolId,
        formed: UnitExpressionId,
        marker: Span,
        frame: usize,
    ) -> bool {
        let Some((peer, peer_birth, rows)) = self.ordered_peer else {
            return false;
        };
        let Some(callback) = self.retained_callback.as_ref() else {
            return false;
        };
        matches!(
            self.transfer,
            MixedLoopTransfer::Continue | MixedLoopTransfer::Break
        ) && self.same_round_peers.is_none()
            && callback.root == self.generation.0
            && callback.birth == self.generation.1
            && callback.frame == frame + 1
            && root != peer
            && root != self.generation.0
            && peer != self.generation.0
            && formed != peer_birth
            && formed != self.generation.1
            && peer_birth != self.generation.1
            && root.source_unit() == self.caller.source_unit()
            && peer.source_unit() == root.source_unit()
            && formed.source_unit() == root.source_unit()
            && peer_birth.source_unit() == root.source_unit()
            && marker.source_id() == self.generation.2.source_id()
            && marker.end() < self.generation.2.start()
            && rows
                .iter()
                .zip(self.points)
                .enumerate()
                .all(|(rank, (row, point))| {
                    row.point() == point
                        && row.target() == UnitDropTarget::Named(peer)
                        && !row.is_conditional_temporary()
                        && row.value_origin().source_id() == marker.source_id()
                        && self.generation.2.end() < row.value_origin().start()
                        && self.actions[rank] == [*row]
                })
            && rows[0].value_origin() == rows[1].value_origin()
    }

    fn compound_exit(
        &self,
        break_exit: Option<(UnitStatementId, UnitExpressionId, UnitExpressionId)>,
    ) -> bool {
        match self.transfer {
            MixedLoopTransfer::Continue => break_exit.is_none(),
            MixedLoopTransfer::Break => {
                break_exit == Some((self.loop_scope.0, self.loop_scope.1, self.guard.3))
            }
            MixedLoopTransfer::Return => false,
        }
    }

    pub(super) fn composite_pending(&self, pending: &[MixedLoopOuterPending]) -> bool {
        let [outer] = pending else {
            return false;
        };
        outer.common_borrow.is_none()
            && self.compound_exit(outer.break_exit)
            && outer.return_drop.is_none()
            && self.compound_identity(
                outer.symbol,
                outer.formation,
                outer.declaration,
                outer.frame,
            )
    }

    /// On an already validated plan, identify only the one invariant plus
    /// younger-peer callback lane. Existing invariant-only and peer-only
    /// consumers do not receive this composed shape accidentally.
    pub fn has_invariant_peer_compound(&self) -> bool {
        let [outer] = self.invariant_outer.as_slice() else {
            return false;
        };
        self.outer_pending.is_empty()
            && outer.common_borrow.is_none()
            && self.compound_exit(outer.break_exit)
            && outer.return_drop.is_none()
            && !outer.post_drop.is_conditional_temporary()
            && self.compound_identity(
                outer.symbol,
                outer.formation,
                outer.declaration,
                outer.frame,
            )
    }
}

impl MixedLoopCleanupProof {
    fn outer_drop_rows<'a>(&'a self, owned: &'a CompilationUnitOwnership) -> &'a [UnitDropFact] {
        if self.plan.has_invariant_peer_compound() {
            // The restored planner tape is the same sealed one used by the
            // retained callback consumer. Never substitute a partial view.
            self.ordinary.as_deref().unwrap_or(&[])
        } else {
            owned.drops()
        }
    }

    /// Explicit intake for a consumer that also verifies the outer invariant's
    /// actual lowering. The default intake does not admit these plans.
    pub fn validated_plan_with_invariant_outer(
        &self,
        typed: &ValidatedCompilationUnitTypes,
        final_types: &UnitFinalTypeReceipt,
        owned: &CompilationUnitOwnership,
    ) -> Option<&MixedLoopPlan> {
        if !self.plan.outer_pending.is_empty()
            || (self.plan.retained_callback.is_some() && self.ordinary.is_none())
            || self.plan.invariant_outers().iter().any(|outer| {
                !self
                    .outer_drop_rows(owned)
                    .iter()
                    .filter(|row| row.target() == UnitDropTarget::Named(outer.symbol()))
                    .eq(outer
                        .return_drop
                        .iter()
                        .chain(std::iter::once(&outer.post_drop)))
            })
        {
            return None;
        }
        if let [older, younger] = self.plan.invariant_outers() {
            if self.plan.transfer == MixedLoopTransfer::Return {
                let older_row = older.return_drop?;
                let younger_row = younger.return_drop?;
                if self.plan.actions[1] != [younger_row, older_row]
                    || owned.drops().iter().position(|row| *row == younger_row)?
                        >= owned.drops().iter().position(|row| *row == older_row)?
                {
                    return None;
                }
            }
            let older = owned
                .drops()
                .iter()
                .position(|row| *row == older.post_drop)?;
            let younger = owned
                .drops()
                .iter()
                .position(|row| *row == younger.post_drop)?;
            if younger >= older {
                return None;
            }
        }
        (owned.is_compatible_with(typed)
            && self.matches_ownership(owned)
            && Arc::ptr_eq(&self.typed, typed.types().analysis_owner())
            && final_types.is_same_analysis(typed.types()))
        .then_some(&self.plan)
    }
}
