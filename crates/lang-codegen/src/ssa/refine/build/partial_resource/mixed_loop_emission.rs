//! Consume a checked mixed loop once on the taken edge and once on its sibling.
mod invariant_outer;
mod nested_break;
#[cfg(test)]
mod outer_return_tests;
use super::super::LoopFrame;
use super::{
    Builder, LoopResourcePhase,
    mixed_loop_input::{MixedLoopInput, OrderedPeer, OrderedPeers},
};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::body::{BlockRef, ROp, RStmt, RTerm, Slot},
};
use invariant_outer::OuterState;
use lang_frontend::{
    ast::StatementId,
    ownership_checking::{MixedLoopTransfer, UnitDropPoint, UnitDropTarget},
    source::Span,
    type_checking::UnitExpressionId,
};

pub(in crate::ssa::refine::build) struct State<'proof> {
    plan: MixedLoopInput<'proof>,
    guard: Option<BlockRef>,
    explicit: Option<BlockRef>,
    natural: Option<BlockRef>,
    pending: Option<Exit>,
    seen_cleanup: OrdinaryCompletion,
    retained_seen: bool,
    peer_drops: [Option<RetainedDropSuffix>; 2],
    peer_owners: [Option<Slot>; 2],
    outers: Vec<OuterState>,
    nested_region: Option<nested_break::Region>,
}

enum Exit {
    Goto(BlockRef),
    Return,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PhysicalEdge {
    Natural,
    Explicit,
}

impl PhysicalEdge {
    fn index(self) -> usize {
        match self {
            Self::Natural => 0,
            Self::Explicit => 1,
        }
    }
}

#[derive(Clone, Copy)]
struct PeerDrop {
    point: UnitDropPoint,
    block: BlockRef,
    start: usize,
    owner: Slot,
    origin: Span,
}

impl PeerDrop {
    fn matches(&self, row: &RStmt) -> bool {
        matches!(row.op, ROp::Drop { owner } if owner == self.owner)
            && row.span == self.origin
            && row.results.is_empty()
            && row.loop_tag.is_none()
            && row.fresh_loop_tag.is_none()
            && row.loan_tag.is_none()
    }
    #[cfg(test)]
    fn order_carrier_drop(
        self,
        point: UnitDropPoint,
        block: BlockRef,
        carrier: Slot,
        rows: &mut [RStmt],
        carrier_first: bool,
    ) -> bool {
        order_carrier_drop(
            RetainedDropSuffix::Single {
                peer: self,
                carrier_first,
            },
            point,
            block,
            carrier,
            rows,
        )
    }
}

/// Exact already-emitted ordinary drop suffix on one authenticated edge.
enum RetainedDropSuffix {
    Single { peer: PeerDrop, carrier_first: bool },
    Sandwich { younger: PeerDrop, older: PeerDrop },
    // Actual enclosing owners on the terminating Return edge only, not
    // same-round peers. The carrier precedes both recorded bare drops.
    OuterReturn { younger: PeerDrop, older: PeerDrop },
}

/// The peer rows already appear in reverse declaration order. Insert the
/// retained carrier after the independently authenticated younger peers.
fn order_carrier_drop(
    checked: RetainedDropSuffix,
    point: UnitDropPoint,
    block: BlockRef,
    carrier: Slot,
    rows: &mut [RStmt],
) -> bool {
    let sandwich;
    let (peers, younger_peers): (&[PeerDrop], usize) = match &checked {
        RetainedDropSuffix::Single {
            peer,
            carrier_first,
        } => (std::slice::from_ref(peer), usize::from(!carrier_first)),
        RetainedDropSuffix::Sandwich { younger, older } => {
            sandwich = [*younger, *older];
            (&sandwich, 1)
        }
        RetainedDropSuffix::OuterReturn { younger, older } => {
            sandwich = [*younger, *older];
            (&sandwich, 0)
        }
    };
    let start = peers[0].start;
    let Some(suffix) = rows.get_mut(start..) else {
        return false;
    };
    let Some((tail, lexical_rows)) = suffix.split_last() else {
        return false;
    };
    if lexical_rows.len() != peers.len()
        || !matches!(tail.op, ROp::Drop { owner } if owner == carrier)
        || !tail.results.is_empty()
        || tail.loop_tag.is_some()
        || tail.fresh_loop_tag.is_some()
        || tail.loan_tag.is_some()
        || !peers
            .iter()
            .zip(lexical_rows.iter())
            .enumerate()
            .all(|(index, (peer, row))| {
                peer.point == point
                    && peer.block == block
                    && peer.start == start + index
                    && peer.owner != carrier
                    && !peers[..index]
                        .iter()
                        .any(|earlier| earlier.owner == peer.owner)
                    && peer.matches(row)
            })
    {
        return false;
    }
    suffix[younger_peers..].rotate_right(1);
    true
}

#[derive(Default)]
struct OrdinaryCompletion {
    natural: bool,
    explicit: bool,
}

impl OrdinaryCompletion {
    fn at(&mut self, edge: PhysicalEdge) -> &mut bool {
        match edge {
            PhysicalEdge::Natural => &mut self.natural,
            PhysicalEdge::Explicit => &mut self.explicit,
        }
    }

    fn seen(&self, edge: PhysicalEdge) -> bool {
        match edge {
            PhysicalEdge::Natural => self.natural,
            PhysicalEdge::Explicit => self.explicit,
        }
    }

    fn complete(&self) -> bool {
        self.natural && self.explicit
    }
}

/// Bind the ordinary emission to its authenticated source point and physical block.
/// Carrier emission is still checked separately on this path.
struct OrdinaryCleanup {
    edge: PhysicalEdge,
    point: UnitDropPoint,
    block: BlockRef,
    start: usize,
    peer: Option<RetainedDropSuffix>,
}

impl<'proof> State<'proof> {
    pub(in crate::ssa::refine::build) fn new(plan: MixedLoopInput<'proof>) -> Self {
        let outers = plan.outers.iter().map(|_| OuterState::default()).collect();
        Self {
            plan,
            guard: None,
            explicit: None,
            natural: None,
            pending: None,
            seen_cleanup: OrdinaryCompletion::default(),
            retained_seen: false,
            peer_drops: [None, None],
            peer_owners: [None; 2],
            outers,
            nested_region: None,
        }
    }

    pub(in crate::ssa::refine::build) fn finish(
        &self,
        body: &crate::ssa::refine::body::RefinedBody,
        span: Span,
    ) -> Result<(), LoweringError> {
        if self.outers.len() != self.plan.outers.len() {
            return Err(invalid(span));
        }
        for (state, expected) in self.outers.iter().zip(&self.plan.outers) {
            state.finish(expected, body, span)?;
        }
        if self.pending.is_some()
            || self.plan.nested_break.is_some()
                != self.nested_region.as_ref().is_some_and(|row| row.finished)
            || self.retained_seen != self.plan.retained.is_some()
            || self.explicit.is_none()
            || self.natural.is_none()
            || self.explicit == self.natural
            || !self.seen_cleanup.complete()
            || self.peer_drops.iter().any(Option::is_some)
        {
            return Err(invalid(span));
        }
        Ok(())
    }

    fn explicit_point(&self) -> UnitDropPoint {
        UnitDropPoint::ControlTransfer(self.plan.transfer().0.3)
    }
}

fn invalid(span: Span) -> LoweringError {
    error(LoweringErrorKind::InvalidModel, span)
}

impl Builder<'_, '_> {
    /// Authenticate the live peer slot at its actual lexical initialization,
    /// before any jump can attach its ordinary peer Drop to an edge.
    pub(super) fn bind_mixed_peer_birth(
        &mut self,
        formed: UnitExpressionId,
        root: lang_frontend::name_resolution::UnitSymbolId,
        marker: Span,
        value: Slot,
        owner: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(state) = self.mixed_loop_cleanup.as_ref() else {
            return Ok(());
        };
        let (index, peer) = match state.plan.peers() {
            OrderedPeers::Single(peer) if peer.root == root => (0, peer.as_ref()),
            OrderedPeers::Sandwich(pair) if pair.younger.root == root => (0, &pair.younger),
            OrderedPeers::Sandwich(pair) if pair.older.root == root => (1, &pair.older),
            _ => return Ok(()),
        };
        let block = self.current(span)?;
        let rows = &self.body.blocks[block.0].statements;
        let Some(EntityType::Value(ty)) = self.body.slots.get(owner.0) else {
            return Err(invalid(span));
        };
        if state.peer_owners[index].is_some()
            || state.peer_owners.contains(&Some(owner))
            || !matches!(
                (peer.precedes_carrier, self.loop_resource),
                (true, LoopResourcePhase::Entered { .. })
                    | (false, LoopResourcePhase::Formed { .. })
            )
            || peer.birth != formed
            || peer.marker != marker
            || value == owner
            || self.bindings.get(&root) != Some(&owner)
            || !matches!(rows.last(), Some(alias)
                if matches!(alias.op, ROp::Alias { source } if source == value)
                    && alias.results.as_slice() == [owner])
        {
            return Err(invalid(span));
        }
        let mut births = rows.iter().filter(|row| row.results.as_slice() == [value]);
        if !births.next().is_some_and(|row| {
            row.span == peer.formation_span
                && matches!(row.op, ROp::HeapAllocate { owner, .. } if owner == *ty)
        }) || births.next().is_some()
        {
            return Err(invalid(span));
        }
        self.mixed_loop_cleanup
            .as_mut()
            .ok_or_else(|| invalid(span))?
            .peer_owners[index] = Some(owner);
        Ok(())
    }

    /// Emit ordinary planner drops before the separately accounted carrier.
    pub(in crate::ssa::refine::build) fn emit_exit_ordinary_cleanup(
        &mut self,
        point: UnitDropPoint,
        selected: &[(usize, UnitDropTarget, Span)],
    ) -> Result<(), LoweringError> {
        let receipt = self.begin_mixed_ordinary_cleanup(point, selected)?;
        let outer = self.begin_invariant_outer_post(point, selected)?;
        self.emit_drops(selected)?;
        self.finish_invariant_outer_post(outer)?;
        if let Some(receipt) = receipt {
            self.finish_mixed_ordinary_cleanup(receipt)?;
        }
        Ok(())
    }

    // Inspect the ordinary emitted instructions, never manufacture a new loan
    // or a synthetic drop. This runs before the nullable join changes either arm.
    pub(super) fn verify_retained_callback(
        &mut self,
        entries: [BlockRef; 2],
        exits: &[BlockRef],
        original: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(state) = self.mixed_loop_cleanup.as_mut() else {
            return Ok(());
        };
        let Some(expected) = state.plan.retained.as_ref() else {
            return Ok(());
        };
        if state.retained_seen
            || entries.as_slice() != exits
            || !self.consumed_drops.contains(&expected.ordinal)
            || self.temporaries.contains_key(&expected.formation)
        {
            return Err(invalid(span));
        }
        let block = self
            .body
            .blocks
            .get(entries[expected.arm].0)
            .ok_or_else(|| invalid(span))?;
        let [
            root,
            captured,
            env,
            place,
            lent,
            view,
            call,
            end_view,
            end_loan,
            drop,
        ] = block.statements.as_slice()
        else {
            return Err(invalid(span));
        };
        if ![root, captured, env, place, lent, view]
            .iter()
            .all(|row| row.results.len() == 1)
            || ![call, end_view, end_loan, drop]
                .iter()
                .all(|row| row.results.is_empty())
            || !matches!(root.op, ROp::RootPlace{owner} if owner==original)
            || !matches!(captured.op,ROp::BorrowBegin{place,kind:LoanKind::Shared} if place==root.results[0])
            || env.span != expected.origin
            || !matches!(&env.op,ROp::ClosureConstruct{thunk,captures,..} if *thunk==expected.thunk && captures.as_slice()==[captured.results[0]])
            || !matches!(place.op, ROp::RootPlace{owner} if owner==env.results[0])
            || !matches!(lent.op,ROp::BorrowBegin{place:source,kind:LoanKind::Shared} if source==place.results[0])
            || !matches!(view.op, ROp::CallableViewOf{source} if source==lent.results[0])
            || call.span != expected.call
            || !matches!(&call.op, ROp::DirectCall{callee, receiver:None,arguments} if *callee==expected.consumer && arguments.as_slice()==[view.results[0]])
            || !matches!(end_view.op, ROp::BorrowEnd{loan} if loan==view.results[0])
            || !matches!(end_loan.op, ROp::BorrowEnd{loan} if loan==lent.results[0])
            || drop.span != expected.origin
            || !matches!(drop.op, ROp::Drop{owner} if owner==env.results[0])
        {
            return Err(invalid(span));
        }
        state.retained_seen = true;
        Ok(())
    }

    pub(in crate::ssa::refine::build) fn bind_mixed_loop_guard(
        &mut self,
        control: UnitExpressionId,
        condition: UnitExpressionId,
        (then_branch, else_branch): (StatementId, Option<StatementId>),
        entry: BlockRef,
        [taken, sibling]: [BlockRef; 2],
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(state) = self.mixed_loop_cleanup.as_mut() else {
            return Ok(());
        };
        let ((guard, expected_condition, arm, _), _) = state.plan.transfer();
        if control != guard {
            return Ok(());
        }
        if state.guard.is_some()
            || (state.plan.nested_break.is_some()
                && state
                    .nested_region
                    .as_ref()
                    .is_none_or(|region| !region.finished || region.exit != entry))
            || condition != expected_condition
            || arm.statement() != then_branch
            || else_branch.is_some()
            || taken == sibling
            || !matches!(self.loop_resource, LoopResourcePhase::Joined { .. })
            || !matches!(self.body.blocks[entry.0].terminator.as_ref(),
                Some((RTerm::Branch { when_true, when_false, .. }, _))
                    if [*when_true, *when_false] == [taken, sibling])
        {
            return Err(invalid(span));
        }
        state.guard = Some(taken);
        Ok(())
    }

    /// Snapshot one physically reached cleanup before its normal emitter runs.
    fn begin_mixed_ordinary_cleanup(
        &self,
        point: UnitDropPoint,
        selected: &[(usize, UnitDropTarget, Span)],
    ) -> Result<Option<OrdinaryCleanup>, LoweringError> {
        let Some(state) = self.mixed_loop_cleanup.as_ref() else {
            return Ok(None);
        };
        let edge = if point == state.plan.carrier().cleanup {
            PhysicalEdge::Natural
        } else if point == state.explicit_point() {
            PhysicalEdge::Explicit
        } else {
            return Ok(None);
        };
        let block = self.current(self.inputs.span)?;
        let ordinary = self.caller_drop_facts();
        let observed = selected
            .iter()
            .map(|(index, target, span)| {
                let actual = ordinary.get(*index)?;
                (actual.point() == point
                    && actual.target() == *target
                    && actual.value_origin() == *span)
                    .then_some(*actual)
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| invalid(self.inputs.span))?;
        if state.seen_cleanup.seen(edge)
            || (edge == PhysicalEdge::Explicit && state.guard != Some(block))
            || !state.plan.matches_ordinary(point, &observed)
        {
            return Err(invalid(self.inputs.span));
        }
        let start = self.body.blocks[block.0].statements.len();
        let anchor = |index, peer: &OrderedPeer| -> Result<PeerDrop, LoweringError> {
            let LoopResourcePhase::Joined {
                original, carrier, ..
            } = self.loop_resource
            else {
                return Err(invalid(self.inputs.span));
            };
            let owner = *self
                .bindings
                .get(&peer.root)
                .ok_or_else(|| invalid(self.inputs.span))?;
            let fact = peer.rows[edge.index()];
            if owner == original
                || owner == carrier
                || state.peer_owners[index] != Some(owner)
                || observed.get(index) != Some(&fact)
                || self.dead.contains(&peer.root)
            {
                return Err(invalid(self.inputs.span));
            }
            Ok(PeerDrop {
                point,
                block,
                start: start + index,
                owner,
                origin: fact.value_origin(),
            })
        };
        let peer = match state.plan.peers() {
            OrderedPeers::None
                if edge == PhysicalEdge::Explicit
                    && state.plan.transfer().1 == MixedLoopTransfer::Return
                    && !state.plan.outers.is_empty() =>
            {
                Some(self.checked_outer_return_suffix(point, selected, block, start)?)
            }
            OrderedPeers::None => None,
            OrderedPeers::Single(peer) if observed.len() == 1 => Some(RetainedDropSuffix::Single {
                peer: anchor(0, peer)?,
                carrier_first: peer.precedes_carrier,
            }),
            OrderedPeers::Sandwich(pair) if observed.len() == 2 => {
                let younger = anchor(0, &pair.younger)?;
                let older = anchor(1, &pair.older)?;
                let LoopResourcePhase::Joined { original, .. } = self.loop_resource else {
                    return Err(invalid(self.inputs.span));
                };
                let slots = &self.body.slots;
                if younger.owner == older.owner
                    || !matches!(slots.get(original.0), Some(EntityType::Value(_)))
                    || slots.get(younger.owner.0) != slots.get(original.0)
                    || slots.get(older.owner.0) != slots.get(original.0)
                {
                    return Err(invalid(self.inputs.span));
                }
                Some(RetainedDropSuffix::Sandwich { younger, older })
            }
            _ => return Err(invalid(self.inputs.span)),
        };
        Ok(Some(OrdinaryCleanup {
            edge,
            point,
            block,
            start,
            peer,
        }))
    }

    /// The authenticated ordinary actions must really emit, in order, on this edge.
    fn finish_mixed_ordinary_cleanup(
        &mut self,
        OrdinaryCleanup {
            edge,
            point,
            block,
            start,
            peer,
        }: OrdinaryCleanup,
    ) -> Result<(), LoweringError> {
        let span = self.inputs.span;
        if self.current(span)? != block {
            return Err(invalid(span));
        }
        let state = self
            .mixed_loop_cleanup
            .as_mut()
            .ok_or_else(|| invalid(span))?;
        let expected = state.plan.ordinary_at(point).ok_or_else(|| invalid(span))?;
        if !self.body.blocks[block.0].statements[start..]
            .iter()
            .filter_map(|row| matches!(row.op, ROp::Drop { .. }).then_some(row.span))
            .eq(expected.iter().map(|fact| fact.value_origin()))
        {
            return Err(invalid(span));
        }
        if let Some(peer) = peer {
            let rows = &self.body.blocks[block.0].statements[start..];
            let exact = match (&peer, rows) {
                (RetainedDropSuffix::Single { peer, .. }, [row]) => peer.matches(row),
                (
                    RetainedDropSuffix::Sandwich { younger, older }
                    | RetainedDropSuffix::OuterReturn { younger, older },
                    [yr, or],
                ) => younger.matches(yr) && older.matches(or),
                _ => false,
            };
            if !exact || state.peer_drops[edge.index()].replace(peer).is_some() {
                return Err(invalid(span));
            }
        }
        *state.seen_cleanup.at(edge) = true;
        Ok(())
    }

    // The ordinary row has already performed its own accounting. Authenticate
    // both bare drops on this actual edge before enforcing reverse source order.
    fn order_mixed_peer_drop(
        &mut self,
        edge: PhysicalEdge,
        point: UnitDropPoint,
        block: BlockRef,
        carrier: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        let state = self
            .mixed_loop_cleanup
            .as_mut()
            .ok_or_else(|| invalid(span))?;
        let anchor = state.peer_drops[edge.index()].take();
        let valid = match (state.plan.peers(), anchor) {
            (OrderedPeers::None, None) => true,
            (OrderedPeers::None, Some(anchor @ RetainedDropSuffix::OuterReturn { .. }))
                if edge == PhysicalEdge::Explicit
                    && state.plan.transfer().1 == MixedLoopTransfer::Return =>
            {
                order_carrier_drop(
                    anchor,
                    point,
                    block,
                    carrier,
                    &mut self.body.blocks[block.0].statements,
                ) && state.mark_outer_return(block)
            }
            (OrderedPeers::Single(_), Some(anchor @ RetainedDropSuffix::Single { .. }))
            | (OrderedPeers::Sandwich(_), Some(anchor @ RetainedDropSuffix::Sandwich { .. })) => {
                order_carrier_drop(
                    anchor,
                    point,
                    block,
                    carrier,
                    &mut self.body.blocks[block.0].statements,
                )
            }
            _ => false,
        };
        if valid { Ok(()) } else { Err(invalid(span)) }
    }

    pub(in crate::ssa::refine::build) fn arm_mixed_loop_goto(
        &mut self,
        jump: UnitExpressionId,
        frame: LoopFrame,
        is_break: bool,
        target: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        self.check_mixed_nested_jump(jump, frame, is_break, target, span)?;
        let Some(state) = self.mixed_loop_cleanup.as_ref() else {
            return Ok(());
        };
        if UnitDropPoint::ControlTransfer(jump) != state.explicit_point() {
            return Ok(());
        }
        let actual_role = if is_break {
            MixedLoopTransfer::Break
        } else {
            MixedLoopTransfer::Continue
        };
        let expected_target = if is_break {
            frame.exit
        } else {
            frame.continue_target
        };
        if actual_role != state.plan.transfer().1
            || expected_target != target
            || frame.statement != state.plan.carrier().statement
            || frame.seq_for.is_some()
            || frame.map_for.is_some()
        {
            return Err(invalid(span));
        }
        self.arm_mixed_loop_exit(Exit::Goto(target), span)
    }

    pub(in crate::ssa::refine::build) fn arm_mixed_loop_return(
        &mut self,
        jump: UnitExpressionId,
        unit_without_value: bool,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(state) = self.mixed_loop_cleanup.as_ref() else {
            return Ok(());
        };
        if UnitDropPoint::ControlTransfer(jump) != state.explicit_point() {
            return Ok(());
        }
        if !unit_without_value || state.plan.transfer().1 != MixedLoopTransfer::Return {
            return Err(invalid(span));
        }
        self.arm_mixed_loop_exit(Exit::Return, span)
    }

    fn arm_mixed_loop_exit(&mut self, exit: Exit, span: Span) -> Result<(), LoweringError> {
        let block = self.current(span)?;
        let state = self
            .mixed_loop_cleanup
            .as_mut()
            .ok_or_else(|| invalid(span))?;
        if state.guard != Some(block)
            || state.explicit.is_some()
            || state.pending.is_some()
            || !state.seen_cleanup.explicit
        {
            return Err(invalid(span));
        }
        state.pending = Some(exit);
        Ok(())
    }

    pub(in crate::ssa::refine::build) fn emit_mixed_loop_transfer(
        &mut self,
        term: &RTerm,
        block: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(state) = self.mixed_loop_cleanup.as_ref() else {
            return Ok(());
        };
        let Some(exit) = &state.pending else {
            return Ok(());
        };
        let LoopResourcePhase::Joined {
            header,
            original,
            carrier,
        } = self.loop_resource
        else {
            return Err(invalid(span));
        };
        let proof = state.plan.carrier();
        if !match (exit, term) {
            (Exit::Goto(expected), RTerm::Goto(actual)) => expected == actual,
            (Exit::Return, RTerm::Return(None)) => true,
            _ => false,
        } || state.guard != Some(block)
            || self.bindings.get(&proof.edge.root) != Some(&original)
            || self.loops.last().is_none_or(|frame| {
                frame.statement != proof.statement || frame.continue_target != header
            })
        {
            return Err(invalid(span));
        }
        let point = state.explicit_point();
        self.push(ROp::Drop { owner: carrier }, Vec::new(), span)?;
        self.order_mixed_peer_drop(PhysicalEdge::Explicit, point, block, carrier, span)?;
        let state = self
            .mixed_loop_cleanup
            .as_mut()
            .ok_or_else(|| invalid(span))?;
        state.pending = None;
        state.explicit = Some(block);
        // Binding and Joined phase must still be available when Refine visits the sibling.
        Ok(())
    }

    pub(in crate::ssa::refine::build) fn is_mixed_natural_cleanup(
        &self,
        point: UnitDropPoint,
    ) -> bool {
        self.mixed_loop_cleanup
            .as_ref()
            .is_some_and(|state| state.plan.carrier().cleanup == point)
    }

    pub(in crate::ssa::refine::build) fn finish_mixed_loop_body(
        &mut self,
        point: UnitDropPoint,
    ) -> Result<(), LoweringError> {
        let span = self.inputs.span;
        let block = self.current(span)?;
        let state = self
            .mixed_loop_cleanup
            .as_ref()
            .ok_or_else(|| invalid(span))?;
        if !state.seen_cleanup.natural
            || state.explicit.is_none()
            || state.explicit == Some(block)
            || state.natural.is_some()
            || state.pending.is_some()
            || state.plan.carrier().cleanup != point
        {
            return Err(invalid(span));
        }
        let LoopResourcePhase::Joined { carrier, .. } = self.loop_resource else {
            return Err(invalid(span));
        };
        self.finish_loop_resource_body(point)?;
        self.order_mixed_peer_drop(PhysicalEdge::Natural, point, block, carrier, span)?;
        self.mixed_loop_cleanup
            .as_mut()
            .ok_or_else(|| invalid(span))?
            .natural = Some(block);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lang_frontend::{
        name_resolution::{SourceUnitInput, index_compilation_unit},
        source::SourceMap,
        type_checking::UnitStatementId,
    };

    #[test]
    fn ordered_mixed_peer_drop_refuses_cross_edge_or_extra_actions() {
        let text = "fun work(): Unit { while (true) { continue } }";
        let mut sources = SourceMap::new();
        let file = sources.add_source("peer.ko", text).unwrap();
        let lexed = lang_frontend::lexer::lex(&sources, file).unwrap();
        let parsed = lang_frontend::parser::parse_file(&sources, &lexed).unwrap();
        let inputs = [SourceUnitInput::new("root", "peer.ko", file, &parsed)];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let source = index.source_units()[0].id();
        let ast = parsed.ast();
        let (body, jump) = ast
            .statements()
            .iter()
            .find_map(|(_, node)| match node.payload() {
                lang_frontend::parser::Statement::While { body, .. } => {
                    ast.expressions().iter().find_map(|(id, node)| {
                        matches!(
                            node.payload(),
                            lang_frontend::parser::Expression::Continue { .. }
                        )
                        .then_some((*body, id))
                    })
                }
                _ => None,
            })
            .unwrap();
        let points = [
            UnitDropPoint::AfterStatement(UnitStatementId::new(source, body)),
            UnitDropPoint::ControlTransfer(UnitExpressionId::new(source, jump)),
        ];
        let marker = sources.span(file, 4, 8).unwrap();
        let [older, carrier, unrelated] = [Slot(2), Slot(3), Slot(4)];
        let block = BlockRef(1);
        let bare = |owner| RStmt {
            loop_tag: None,
            fresh_loop_tag: None,
            loan_tag: None,
            op: ROp::Drop { owner },
            results: vec![],
            span: marker,
        };
        for i in 0..2 {
            let anchor = PeerDrop {
                point: points[i],
                block,
                start: 1,
                owner: older,
                origin: marker,
            };
            let owner = |row: &RStmt| match row.op {
                ROp::Drop { owner } => owner,
                _ => panic!("expected actual drop"),
            };
            let mut rows = [bare(unrelated), bare(older), bare(carrier)];
            assert!(!anchor.order_carrier_drop(points[1 - i], block, carrier, &mut rows, true));
            assert!(!anchor.order_carrier_drop(points[i], BlockRef(9), carrier, &mut rows, true));
            assert_eq!(rows.each_ref().map(owner), [unrelated, older, carrier]);
            assert!(anchor.order_carrier_drop(points[i], block, carrier, &mut rows, true));
            assert_eq!(rows.each_ref().map(owner), [unrelated, carrier, older]);
            assert!(!anchor.order_carrier_drop(points[i], block, carrier, &mut rows, true));
            let mut extra = [bare(unrelated), bare(older), bare(unrelated), bare(carrier)];
            assert!(!anchor.order_carrier_drop(points[i], block, carrier, &mut extra, true));
            assert_eq!(
                extra.each_ref().map(owner),
                [unrelated, older, unrelated, carrier]
            );
        }
    }
    #[test]
    fn exact_sandwich_suffix_orders_the_carrier_between_its_peers() {
        let text = "fun work(): Unit { while (true) { val older = 1; val item = 2; val younger = 3; continue } }";
        let mut sources = SourceMap::new();
        let file = sources.add_source("peer-order.ko", text).unwrap();
        let lexed = lang_frontend::lexer::lex(&sources, file).unwrap();
        let parsed = lang_frontend::parser::parse_file(&sources, &lexed).unwrap();
        let inputs = [SourceUnitInput::new("root", "peer-order.ko", file, &parsed)];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let source = index.source_units()[0].id();
        let ast = parsed.ast();
        let body = ast
            .statements()
            .iter()
            .find_map(|(_, node)| match node.payload() {
                lang_frontend::parser::Statement::While { body, .. } => Some(*body),
                _ => None,
            })
            .unwrap();
        let jump = ast
            .expressions()
            .iter()
            .find_map(|(id, node)| {
                matches!(
                    node.payload(),
                    lang_frontend::parser::Expression::Continue { .. }
                )
                .then_some(id)
            })
            .unwrap();
        let location = |name: &str| {
            let start = text.find(name).unwrap();
            sources.span(file, start, start + name.len()).unwrap()
        };
        let [older, carrier, younger] = [Slot(2), Slot(3), Slot(4)];
        let [older_span, carrier_span, younger_span] = ["older", "item", "younger"].map(location);
        let bare = |owner, span| RStmt {
            loop_tag: None,
            fresh_loop_tag: None,
            loan_tag: None,
            op: ROp::Drop { owner },
            results: vec![],
            span,
        };
        let signature = |row: &RStmt| match row.op {
            ROp::Drop { owner } => (owner, row.span),
            _ => panic!("expected a bare drop"),
        };
        for (point, block) in [
            (
                UnitDropPoint::AfterStatement(UnitStatementId::new(source, body)),
                BlockRef(1),
            ),
            (
                UnitDropPoint::ControlTransfer(UnitExpressionId::new(source, jump)),
                BlockRef(2),
            ),
        ] {
            let peers = [
                PeerDrop {
                    point,
                    block,
                    start: 0,
                    owner: younger,
                    origin: younger_span,
                },
                PeerDrop {
                    point,
                    block,
                    start: 1,
                    owner: older,
                    origin: older_span,
                },
            ];
            let mut rows = [
                bare(younger, younger_span),
                bare(older, older_span),
                bare(carrier, carrier_span),
            ];
            let [younger_anchor, older_anchor] = peers;
            let order = |at, current_block, rows: &mut [RStmt]| {
                order_carrier_drop(
                    RetainedDropSuffix::Sandwich {
                        younger: younger_anchor,
                        older: older_anchor,
                    },
                    at,
                    current_block,
                    carrier,
                    rows,
                )
            };
            assert!(!order(point, BlockRef(9), &mut rows));
            let mut swapped = [
                bare(older, older_span),
                bare(younger, younger_span),
                bare(carrier, carrier_span),
            ];
            assert!(!order(point, block, &mut swapped));
            let mut duplicate = [
                bare(younger, younger_span),
                bare(younger, older_span),
                bare(carrier, carrier_span),
            ];
            assert!(!order(point, block, &mut duplicate));
            let mut extra = [
                bare(younger, younger_span),
                bare(carrier, carrier_span),
                bare(older, older_span),
                bare(carrier, carrier_span),
            ];
            assert!(!order(point, block, &mut extra));
            let mut only_one_peer = [bare(younger, younger_span), bare(carrier, carrier_span)];
            assert!(!order(point, block, &mut only_one_peer));
            assert_eq!(
                rows.each_ref().map(signature),
                [
                    (younger, younger_span),
                    (older, older_span),
                    (carrier, carrier_span)
                ]
            );
            assert!(order(point, block, &mut rows));
            assert_eq!(
                rows.each_ref().map(signature),
                [
                    (younger, younger_span),
                    (carrier, carrier_span),
                    (older, older_span)
                ]
            );
        }
    }
}
