//! Validate the actual invariant slot, emitted loop region and original ordinary lexical drop.
use super::*;
use crate::ssa::refine::{
    body::{RBlock, RefinedBody},
    build::partial_resource::mixed_loop_input::{CommonBorrow, InvariantOuter},
};
use lang_frontend::{name_resolution::UnitSymbolId, type_checking::UnitStatementId};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct OuterState {
    binding: Option<(Slot, Slot)>,
    region: Option<Region>,
    common_borrow: Option<CommonChain>,
    completed: bool,
    post_seen: bool,
    return_seen: Option<BlockRef>,
}

struct Region {
    preheader: BlockRef,
    header: BlockRef,
    body: BlockRef,
    finished: BlockRef,
    exit: BlockRef,
    first_extra: usize,
    split_join: Option<BlockRef>,
}

#[derive(Clone, Copy)]
struct CommonChain {
    block: BlockRef,
    start: usize,
    place: Slot,
    loan: Slot,
}

impl CommonChain {
    fn contains(self, block: BlockRef, index: usize) -> bool {
        block == self.block && (self.start..self.start + 4).contains(&index)
    }

    fn matches(
        self,
        body: &RefinedBody,
        [allocation, owner]: [Slot; 2],
        expected: &CommonBorrow,
    ) -> bool {
        let Some(rows) = body
            .blocks
            .get(self.block.0)
            .and_then(|block| block.statements.get(self.start..self.start + 4))
        else {
            return false;
        };
        let [root, begin, call, end] = rows else {
            return false;
        };
        let Some(EntityType::Value(target)) = body.slots.get(owner.0).copied() else {
            return false;
        };
        matches!(root.op, ROp::RootPlace { owner: actual } if actual == owner)
            && root.results.as_slice() == [self.place]
            && matches!(begin.op, ROp::BorrowBegin { place: actual, kind: LoanKind::Shared } if actual == self.place)
            && begin.results.as_slice() == [self.loan]
            && matches!(&call.op, ROp::DirectCall { callee, receiver: None, arguments } if *callee == expected.callee && arguments.as_slice() == [self.loan])
            && matches!(end.op, ROp::BorrowEnd { loan: actual } if actual == self.loan)
            && call.span == expected.call_span
            && begin.span == expected.argument_span
            && call.results.is_empty()
            && end.results.is_empty()
            && rows
                .iter()
                .all(|row| row.loop_tag.is_none() && row.fresh_loop_tag.is_none())
            && [allocation, owner, self.place, self.loan]
                .into_iter()
                .collect::<BTreeSet<_>>()
                .len()
                == 4
            && body.slots.get(self.place.0) == Some(&EntityType::Place(target))
            && body.slots.get(self.loan.0)
                == Some(&EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                })
    }

    fn isolated(self, body: &RefinedBody) -> bool {
        let slots = [self.place, self.loan];
        !body.parameters.iter().any(|slot| slots.contains(slot))
            && body.blocks.iter().enumerate().all(|(index, block)| {
                !block.pinned.iter().any(|slot| slots.contains(slot))
                    && !block.view.is_some_and(|view| slots.contains(&view))
                    && !block.terminator.as_ref().is_some_and(|(term, _)| {
                        term.operands().iter().any(|slot| slots.contains(slot))
                    })
                    && block.statements.iter().enumerate().all(|(row, stmt)| {
                        self.contains(BlockRef(index), row)
                            || !stmt
                                .op
                                .operands()
                                .iter()
                                .chain(&stmt.results)
                                .any(|slot| slots.contains(slot))
                    })
            })
    }
}

// Reachability only within one actual iteration: the loop header is a hard
// boundary, so a next-generation path cannot serve as dominance evidence.
fn reachable(
    blocks: &[RBlock],
    actual: &BTreeSet<BlockRef>,
    header: BlockRef,
    start: BlockRef,
    target: BlockRef,
    avoided: Option<BlockRef>,
) -> bool {
    let mut seen = BTreeSet::new();
    let mut todo = vec![start];
    while let Some(block) = todo.pop() {
        if block == header
            || Some(block) == avoided
            || !actual.contains(&block)
            || !seen.insert(block)
        {
            continue;
        }
        if block == target {
            return true;
        }
        if let Some((term, _)) = blocks.get(block.0).and_then(|row| row.terminator.as_ref()) {
            todo.extend(term.successors());
        }
    }
    false
}

pub(super) struct PostEmission {
    index: usize,
    block: BlockRef,
    start: usize,
    owner: Slot,
    origin: Span,
}

impl OuterState {
    pub(super) fn finish(
        &self,
        expected: &InvariantOuter,
        body: &RefinedBody,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some((allocation, owner)) = self.binding else {
            return Err(invalid(span));
        };
        let drops = body.blocks.iter().flat_map(|block| &block.statements).filter(|row|
            matches!(row.op, ROp::Drop { owner: actual } if actual == owner || actual == allocation)).count();
        let common = expected.common_borrow.as_ref();
        if !self.completed
            || self.region.is_some()
            || !self.post_seen
            || drops != 1 + usize::from(expected.returned.is_some())
            || self.return_seen.is_some() != expected.returned.is_some()
            || match (common, self.common_borrow) {
                (None, None) => false,
                (Some(expected), Some(chain)) => {
                    !chain.matches(body, [allocation, owner], expected) || !chain.isolated(body)
                }
                _ => true,
            }
        {
            return Err(invalid(span));
        }
        Ok(())
    }
}

impl State<'_> {
    pub(super) fn mark_outer_return(&mut self, block: BlockRef) -> bool {
        if self.outers.len() != 2
            || self.outers.iter().any(|outer| {
                outer.return_seen.is_some() || outer.region.is_none() || outer.completed
            })
        {
            return false;
        }
        for outer in &mut self.outers {
            outer.return_seen = Some(block);
        }
        true
    }
}

impl Builder<'_, '_> {
    pub(super) fn checked_outer_return_suffix(
        &self,
        point: UnitDropPoint,
        selected: &[(usize, UnitDropTarget, Span)],
        block: BlockRef,
        start: usize,
    ) -> Result<RetainedDropSuffix, LoweringError> {
        let span = self.inputs.span;
        let state = self
            .mixed_loop_cleanup
            .as_ref()
            .ok_or_else(|| invalid(span))?;
        let [older, younger] = state.plan.outers.as_slice() else {
            return Err(invalid(span));
        };
        let [old_state, young_state] = state.outers.as_slice() else {
            return Err(invalid(span));
        };
        let [
            (young_i, young_target, young_origin),
            (old_i, old_target, old_origin),
        ] = selected
        else {
            return Err(invalid(span));
        };
        let LoopResourcePhase::Joined {
            original, carrier, ..
        } = self.loop_resource
        else {
            return Err(invalid(span));
        };
        let check = |expected: &InvariantOuter,
                     outer: &OuterState,
                     index: usize,
                     target,
                     origin,
                     offset| {
            let (fact, ordinal) = expected.returned?;
            let (allocation, owner) = outer.binding?;
            (index == ordinal
                && fact.point() == point
                && fact.target() == target
                && fact.value_origin() == origin
                && origin == expected.marker
                && self.caller_drop_facts().get(index) == Some(&fact)
                && self.bindings.get(&expected.root) == Some(&owner)
                && !self.dead.contains(&expected.root)
                && outer.region.is_some()
                && !outer.completed
                && outer.return_seen.is_none()
                && ![allocation, owner]
                    .iter()
                    .any(|slot| [original, carrier].contains(slot)))
            .then_some(PeerDrop {
                point,
                block,
                start: start + offset,
                owner,
                origin,
            })
        };
        let younger = check(
            younger,
            young_state,
            *young_i,
            *young_target,
            *young_origin,
            0,
        )
        .ok_or_else(|| invalid(span))?;
        let older = check(older, old_state, *old_i, *old_target, *old_origin, 1)
            .ok_or_else(|| invalid(span))?;
        if younger.owner == older.owner || state.guard != Some(block) || *young_i >= *old_i {
            return Err(invalid(span));
        }
        Ok(RetainedDropSuffix::OuterReturn { younger, older })
    }

    pub(in crate::ssa::refine::build) fn bind_invariant_outer_birth(
        &mut self,
        formed: UnitExpressionId,
        root: UnitSymbolId,
        marker: Span,
        value: Slot,
        owner: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(state) = self.mixed_loop_cleanup.as_ref() else {
            return Ok(());
        };
        let Some(index) = state
            .plan
            .outers
            .iter()
            .position(|outer| outer.root == root)
        else {
            if state.plan.outers.len() == 2
                && state.plan.carrier().edge.root == root
                && state.outers.iter().any(|outer| {
                    outer.binding.is_none_or(|(allocation, bound)| {
                        [allocation, bound]
                            .iter()
                            .any(|slot| [value, owner].contains(slot))
                    })
                })
            {
                return Err(invalid(span));
            }
            return Ok(());
        };
        let expected = &state.plan.outers[index];
        let outer = &state.outers[index];
        let block = self.current(span)?;
        let rows = &self.body.blocks[block.0].statements;
        let (ty, _) = self.partial_resource_types(owner, span)?;
        if outer.binding.is_some()
            || outer.region.is_some()
            || state.outers.iter().any(|other| {
                other.binding.is_some_and(|(allocation, bound)| {
                    [allocation, bound]
                        .iter()
                        .any(|slot| [value, owner].contains(slot))
                })
            })
            || !matches!(self.loop_resource, LoopResourcePhase::Idle)
            || formed != expected.formation
            || marker != expected.marker
            || owner == value
            || self.ssa_type(expected.resource, span)? != ty
            || self.body.slots.get(value.0) != Some(&EntityType::Value(ty))
            || self.bindings.get(&root) != Some(&owner)
            || !matches!(rows.last(), Some(alias) if matches!(alias.op, ROp::Alias { source } if source == value) && alias.results.as_slice() == [owner])
        {
            return Err(invalid(span));
        }
        let mut births = rows.iter().filter(|row| row.results.as_slice() == [value]);
        if !births.next().is_some_and(|row| {
            row.span == expected.formation_span
                && matches!(row.op, ROp::HeapAllocate { owner: actual, .. } if actual == ty)
        }) || births.next().is_some()
        {
            return Err(invalid(span));
        }
        self.mixed_loop_cleanup
            .as_mut()
            .ok_or_else(|| invalid(span))?
            .outers[index]
            .binding = Some((value, owner));
        Ok(())
    }

    pub(in crate::ssa::refine::build) fn begin_invariant_outer_loop(
        &mut self,
        statement: UnitStatementId,
        [header, body, finished, exit]: [BlockRef; 4],
        span: Span,
    ) -> Result<(), LoweringError> {
        if !self.mixed_loop_cleanup.as_ref().is_some_and(|state| {
            !state.plan.outers.is_empty() && state.plan.carrier().statement == statement
        }) {
            return Ok(());
        }
        self.sync_dead();
        let state = self
            .mixed_loop_cleanup
            .as_ref()
            .ok_or_else(|| invalid(span))?;
        let preheader = self.current(span)?;
        let blocks = [header, body, finished, exit];
        let first_extra = self.body.blocks.len();
        if state.outers.len() != state.plan.outers.len()
            || state
                .outers
                .iter()
                .zip(&state.plan.outers)
                .any(|(outer, expected)| {
                    outer
                        .binding
                        .is_none_or(|(_, owner)| self.bindings.get(&expected.root) != Some(&owner))
                        || outer.region.is_some()
                        || outer.completed
                        || outer.post_seen
                        || self.dead.contains(&expected.root)
                })
            || blocks.into_iter().collect::<BTreeSet<_>>().len() != 4
            || blocks.iter().any(|block| {
                *block == preheader
                    || self.body.blocks.get(block.0).is_none_or(|row| {
                        row.has_predecessor
                            || !row.statements.is_empty()
                            || row.terminator.is_some()
                    })
            })
        {
            return Err(invalid(span));
        }
        let state = self
            .mixed_loop_cleanup
            .as_mut()
            .ok_or_else(|| invalid(span))?;
        for outer in &mut state.outers {
            outer.region = Some(Region {
                preheader,
                header,
                body,
                finished,
                exit,
                first_extra,
                split_join: None,
            });
        }
        Ok(())
    }

    /// Remember the actual split join after the existing carrier proof accepted
    /// both physical predecessor edges; no-op for the unchanged invariant case.
    pub(in crate::ssa::refine::build) fn bind_invariant_outer_split_join(
        &mut self,
        join: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(state) = self.mixed_loop_cleanup.as_mut() else {
            return Ok(());
        };
        let compound =
            state.plan.outers.len() == 1 && matches!(state.plan.peers(), OrderedPeers::Single(_));
        if state.plan.outers.len() == 2 || compound {
            let LoopResourcePhase::Joined {
                original, carrier, ..
            } = self.loop_resource
            else {
                return Err(invalid(span));
            };
            if state.outers.iter().any(|outer| {
                outer.binding.is_none_or(|(allocation, bound)| {
                    [allocation, bound].iter().any(|slot| {
                        [original, carrier].contains(slot)
                            || (compound && state.peer_owners.contains(&Some(*slot)))
                    })
                })
            }) {
                return Err(invalid(span));
            }
        }
        let mut selected = state
            .plan
            .outers
            .iter()
            .enumerate()
            .filter(|(_, outer)| outer.common_borrow.is_some());
        let Some((ordinal, _)) = selected.next() else {
            return Ok(());
        };
        if selected.next().is_some() {
            return Err(invalid(span));
        }
        let region = state.outers[ordinal]
            .region
            .as_mut()
            .ok_or_else(|| invalid(span))?;
        if region.split_join.replace(join).is_some()
            || [region.header, region.body, region.finished, region.exit].contains(&join)
        {
            return Err(invalid(span));
        }
        Ok(())
    }

    pub(in crate::ssa::refine::build) fn finish_invariant_outer_loop(
        &mut self,
        statement: UnitStatementId,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(state) = self.mixed_loop_cleanup.as_ref() else {
            return Ok(());
        };
        if state.plan.carrier().statement != statement || state.plan.outers.is_empty() {
            return Ok(());
        }
        let common_borrows: Vec<_> = state
            .plan
            .outers
            .iter()
            .zip(&state.outers)
            .map(|(expected, outer)| self.check_invariant_outer_loop(state, expected, outer, span))
            .collect::<Result<_, _>>()?;
        let state = self
            .mixed_loop_cleanup
            .as_mut()
            .ok_or_else(|| invalid(span))?;
        for (outer, common_borrow) in state.outers.iter_mut().zip(common_borrows) {
            outer.common_borrow = common_borrow;
            outer.region = None;
            outer.completed = true;
        }
        Ok(())
    }

    fn check_invariant_outer_loop(
        &self,
        state: &State<'_>,
        expected: &InvariantOuter,
        outer: &OuterState,
        span: Span,
    ) -> Result<Option<CommonChain>, LoweringError> {
        let Some(region) = outer.region.as_ref() else {
            return Err(invalid(span));
        };
        let Some((allocation, owner)) = outer.binding else {
            return Err(invalid(span));
        };
        let slots = [allocation, owner];
        let blocks = &self.body.blocks;
        let actual: BTreeSet<_> = [region.header, region.body, region.finished]
            .into_iter()
            .chain((region.first_extra..blocks.len()).map(BlockRef))
            .collect();
        let empty_exit = blocks.get(region.exit.0).is_some_and(|row| {
            row.has_predecessor
                && row.statements.is_empty()
                && row.terminator.is_none()
                && !row.pinned.iter().any(|slot| slots.contains(slot))
                && !row.view.is_some_and(|view| slots.contains(&view))
        });
        if outer.completed
            || outer.post_seen
            || !matches!(self.loop_resource, LoopResourcePhase::Closed)
            || !state.seen_cleanup.complete()
            || state.explicit.is_none_or(|block| !actual.contains(&block))
            || state.natural.is_none_or(|block| !actual.contains(&block))
            || self.bindings.get(&expected.root) != Some(&owner)
            || self
                .entry_dead
                .get(&region.exit)
                .is_some_and(|dead| dead.contains(&expected.root))
            || !empty_exit
            || (state.plan.transfer().1 == MixedLoopTransfer::Break
                && (state.explicit.is_none_or(|block| !matches!(blocks[block.0].terminator.as_ref(), Some((RTerm::Goto(target), _)) if *target == region.exit))
                    || state.natural.is_none_or(|block| !matches!(blocks[block.0].terminator.as_ref(), Some((RTerm::Goto(target), _)) if *target == region.header))))
            || !matches!(blocks[region.header.0].terminator.as_ref(),
                Some((RTerm::Branch { when_true, when_false, .. }, _)) if [*when_true, *when_false] == [region.body, region.finished])
            || !matches!(blocks[region.finished.0].terminator.as_ref(), Some((RTerm::Goto(target), _)) if *target == region.exit)
        {
            return Err(invalid(span));
        }
        let returned = expected
            .returned
            .and_then(|(fact, _)| state.explicit.map(|block| (block, fact)));
        if outer.return_seen != returned.map(|(block, _)| block) {
            return Err(invalid(span));
        }
        if state.plan.outers.len() == 2
            || (state.plan.outers.len() == 1
                && matches!(state.plan.peers(), OrderedPeers::Single(_)))
        {
            let explicit = state.explicit.ok_or_else(|| invalid(span))?;
            let natural = state.natural.ok_or_else(|| invalid(span))?;
            let transfer = state.plan.transfer().1;
            if explicit == natural
                || !matches!(blocks[region.preheader.0].terminator.as_ref(), Some((RTerm::Goto(target), _)) if *target == region.header)
                || [explicit, natural].iter().any(|block| {
                    !reachable(blocks, &actual, region.header, region.body, *block, None)
                        || if *block == explicit {
                            match transfer {
                                MixedLoopTransfer::Return => !matches!(blocks[block.0].terminator.as_ref(), Some((RTerm::Return(None), _))),
                                MixedLoopTransfer::Break => !matches!(blocks[block.0].terminator.as_ref(), Some((RTerm::Goto(target), _)) if *target == region.exit),
                                MixedLoopTransfer::Continue => !matches!(blocks[block.0].terminator.as_ref(), Some((RTerm::Goto(target), _)) if *target == region.header),
                            }
                        } else {
                            !matches!(blocks[block.0].terminator.as_ref(), Some((RTerm::Goto(target), _)) if *target == region.header)
                        }
                })
                || actual.iter().any(|block| {
                    blocks[block.0].terminator.as_ref().is_some_and(|(term, _)| {
                        term.successors().iter().any(|target| {
                            (*target == region.header
                                && *block != natural
                                && (*block != explicit || transfer != MixedLoopTransfer::Continue))
                                || (*target == region.exit
                                    && *block != region.finished
                                    && (*block != explicit || transfer != MixedLoopTransfer::Break))
                        })
                    })
                })
                || blocks.iter().enumerate().any(|(index, block)| {
                    let source = BlockRef(index);
                    !actual.contains(&source) && block.terminator.as_ref().is_some_and(|(term, _)| {
                        term.successors().iter().any(|target| {
                            (actual.contains(target)
                                && !(source == region.preheader && *target == region.header))
                                || *target == region.exit
                        })
                    })
                })
            {
                return Err(invalid(span));
            }
        }
        let common_borrow = if let Some(expected) = expected.common_borrow.as_ref() {
            let explicit = state.explicit.ok_or_else(|| invalid(span))?;
            let natural = state.natural.ok_or_else(|| invalid(span))?;
            Some(Self::check_common_outer_borrow(
                &self.body,
                &actual,
                region,
                ([explicit, natural], state.plan.transfer().1),
                slots,
                expected,
                span,
            )?)
        } else {
            None
        };
        for block in &actual {
            let row = blocks.get(block.0).ok_or_else(|| invalid(span))?;
            if row.statements.iter().enumerate().any(|(index, stmt)| {
                if common_borrow.is_some_and(|chain| chain.contains(*block, index)) {
                    return false;
                }
                if returned.is_some_and(|(end, fact)| {
                    end == *block
                        && (PeerDrop {
                            point: fact.point(),
                            block: end,
                            start: index,
                            owner,
                            origin: fact.value_origin(),
                        })
                        .matches(stmt)
                }) {
                    return false;
                }
                stmt.op
                    .operands()
                    .iter()
                    .chain(&stmt.results)
                    .any(|slot| slots.contains(slot))
            }) || row.view.is_some_and(|view| slots.contains(&view))
                || row.pinned.iter().any(|slot| slots.contains(slot))
                || row.terminator.as_ref().is_some_and(|(term, _)| {
                    term.operands().iter().any(|slot| slots.contains(slot))
                        || (matches!(
                            term,
                            RTerm::Return(_)
                                | RTerm::BorrowReturn { .. }
                                | RTerm::RangeReturn { .. }
                        ) && !returned.is_some_and(|(end, _)| {
                            end == *block && matches!(term, RTerm::Return(None))
                        }))
                        || term
                            .successors()
                            .iter()
                            .any(|target| !actual.contains(target) && *target != region.exit)
                })
                || (row.has_predecessor && row.terminator.is_none())
            {
                return Err(invalid(span));
            }
        }
        Ok(common_borrow)
    }

    fn check_common_outer_borrow(
        body: &RefinedBody,
        actual: &BTreeSet<BlockRef>,
        region: &Region,
        ([explicit, natural], transfer): ([BlockRef; 2], MixedLoopTransfer),
        slots: [Slot; 2],
        expected: &CommonBorrow,
        span: Span,
    ) -> Result<CommonChain, LoweringError> {
        let blocks = &body.blocks;
        let join = region.split_join.ok_or_else(|| invalid(span))?;
        let mut chain = None;
        for &block in actual {
            if [region.header, region.finished, explicit, natural].contains(&block) {
                continue;
            }
            let rows = &blocks.get(block.0).ok_or_else(|| invalid(span))?.statements;
            for (start, window) in rows.windows(4).enumerate() {
                let [root, begin, _, _] = window else {
                    continue;
                };
                let ([place], [loan]) = (root.results.as_slice(), begin.results.as_slice()) else {
                    continue;
                };
                let candidate = CommonChain {
                    block,
                    start,
                    place: *place,
                    loan: *loan,
                };
                if candidate.matches(body, slots, expected) && chain.replace(candidate).is_some() {
                    return Err(invalid(span));
                }
            }
        }
        let chain = chain.ok_or_else(|| invalid(span))?;
        let reaches =
            |from, to, avoided| reachable(blocks, actual, region.header, from, to, avoided);
        let explicit_target = match transfer {
            MixedLoopTransfer::Continue => region.header,
            MixedLoopTransfer::Break => region.exit,
            MixedLoopTransfer::Return => return Err(invalid(span)),
        };
        if !chain.isolated(body)
            || explicit == natural
            || !reaches(region.body, join, None)
            || !reaches(join, chain.block, None)
            || reaches(region.body, chain.block, Some(join))
            || [explicit, natural].into_iter().any(|cleanup| {
                !reaches(chain.block, cleanup, None)
                    || reaches(region.body, cleanup, Some(chain.block))
                    || !matches!(blocks[cleanup.0].terminator.as_ref(), Some((RTerm::Goto(target), _)) if *target == if cleanup == explicit { explicit_target } else { region.header })
            })
            // Only the two authenticated cleanup edges may target the header/exit.
            // A third backedge or direct loop exit would bypass this proof.
            || actual.iter().any(|block| {
                blocks[block.0].terminator.as_ref().is_some_and(|(term, _)| {
                    term.successors().iter().any(|target| {
                        (*target == region.header && *block != natural
                            && (*block != explicit || transfer != MixedLoopTransfer::Continue))
                            || (*target == region.exit && *block != region.finished
                                && (*block != explicit || transfer != MixedLoopTransfer::Break))
                    })
                })
            })
            // A separate entry into a physical loop block would invalidate
            // dominance checked from the authenticated header body edge.
            || blocks.iter().enumerate().any(|(index, block)| {
                let source = BlockRef(index);
                !actual.contains(&source) && block.terminator.as_ref().is_some_and(|(term, _)| {
                    term.successors().iter().any(|target| {
                        actual.contains(target)
                            && !(source == region.preheader && *target == region.header)
                    })
                })
            })
            // No intra-iteration cycle can execute the common call again.
            || blocks[chain.block.0].terminator.as_ref().is_none_or(|(term, _)| {
                term.successors().into_iter().any(|next| reaches(next, chain.block, None))
            })
        {
            return Err(invalid(span));
        }
        Ok(chain)
    }

    pub(super) fn begin_invariant_outer_post(
        &mut self,
        point: UnitDropPoint,
        selected: &[(usize, UnitDropTarget, Span)],
    ) -> Result<Vec<PostEmission>, LoweringError> {
        let Some(state) = self.mixed_loop_cleanup.as_ref() else {
            return Ok(Vec::new());
        };
        let Some(first) = state.plan.outers.first() else {
            return Ok(Vec::new());
        };
        if point != first.post.point() {
            if state.plan.transfer().1 == MixedLoopTransfer::Return
                && state.plan.outers.len() == 2
                && point == state.explicit_point()
            {
                return Ok(Vec::new());
            }
            return if selected.iter().any(|(_, target, _)| {
                state
                    .plan
                    .outers
                    .iter()
                    .any(|outer| outer.post.target() == *target)
            }) {
                Err(invalid(self.inputs.span))
            } else {
                Ok(Vec::new())
            };
        }
        self.sync_dead();
        let state = self
            .mixed_loop_cleanup
            .as_ref()
            .ok_or_else(|| invalid(self.inputs.span))?;
        let block = self.current(self.inputs.span)?;
        let start = self.body.blocks[block.0].statements.len();
        let mut receipts = Vec::new();
        let mut previous = None;
        for (index, (expected, outer)) in state
            .plan
            .outers
            .iter()
            .zip(&state.outers)
            .enumerate()
            .rev()
        {
            let Some((_, owner)) = outer.binding else {
                return Err(invalid(self.inputs.span));
            };
            let mut matching = selected
                .iter()
                .enumerate()
                .filter(|(_, (_, target, _))| *target == expected.post.target());
            let Some((position, (ordinal, _, origin))) = matching.next() else {
                return Err(invalid(self.inputs.span));
            };
            if matching.next().is_some()
                || expected.post.point() != point
                || previous.is_some_and(|earlier| earlier >= position)
                || !outer.completed
                || outer.region.is_some()
                || outer.post_seen
                || self.bindings.get(&expected.root) != Some(&owner)
                || self.dead.contains(&expected.root)
                || *ordinal != expected.ordinal
                || *origin != expected.marker
                || self.caller_drop_facts().get(*ordinal) != Some(&expected.post)
            {
                return Err(invalid(self.inputs.span));
            }
            previous = Some(position);
            receipts.push(PostEmission {
                index,
                block,
                start,
                owner,
                origin: *origin,
            });
        }
        Ok(receipts)
    }

    pub(super) fn finish_invariant_outer_post(
        &mut self,
        receipts: Vec<PostEmission>,
    ) -> Result<(), LoweringError> {
        let mut previous = None;
        for receipt in &receipts {
            let rows = self.body.blocks[receipt.block.0]
                .statements
                .get(receipt.start..)
                .ok_or_else(|| invalid(receipt.origin))?;
            let mut drops = rows
                .iter()
                .enumerate()
                .filter(|(_, row)| matches!(row.op, ROp::Drop { owner } if owner == receipt.owner));
            let Some((position, row)) = drops.next() else {
                return Err(invalid(receipt.origin));
            };
            if self.current(receipt.origin)? != receipt.block
                || previous.is_some_and(|earlier| earlier >= position)
                || row.span != receipt.origin
                || !row.results.is_empty()
                || row.loop_tag.is_some()
                || row.fresh_loop_tag.is_some()
                || row.loan_tag.is_some()
                || drops.next().is_some()
            {
                return Err(invalid(receipt.origin));
            }
            previous = Some(position);
        }
        for receipt in receipts {
            self.mixed_loop_cleanup
                .as_mut()
                .ok_or_else(|| invalid(receipt.origin))?
                .outers[receipt.index]
                .post_seen = true;
        }
        Ok(())
    }
}
