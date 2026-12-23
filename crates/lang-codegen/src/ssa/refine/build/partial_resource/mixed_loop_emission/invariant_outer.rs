//! Validate the actual invariant slot, emitted loop region and original ordinary lexical drop.
use super::*;
use crate::ssa::refine::{
    body::RefinedBody, build::partial_resource::mixed_loop_input::InvariantOuter,
};
use lang_frontend::{name_resolution::UnitSymbolId, type_checking::UnitStatementId};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct OuterState {
    binding: Option<(Slot, Slot)>,
    region: Option<Region>,
    completed: bool,
    post_seen: bool,
}

struct Region {
    header: BlockRef,
    body: BlockRef,
    finished: BlockRef,
    exit: BlockRef,
    first_extra: usize,
}

pub(super) struct PostEmission {
    block: BlockRef,
    start: usize,
    owner: Slot,
    origin: Span,
}

impl OuterState {
    pub(super) fn finish(
        &self,
        expected: Option<&InvariantOuter>,
        body: &RefinedBody,
        span: Span,
    ) -> Result<(), LoweringError> {
        if expected.is_none() {
            if self.binding.is_none() && self.region.is_none() && !self.completed && !self.post_seen
            {
                return Ok(());
            }
            return Err(invalid(span));
        }
        let Some((allocation, owner)) = self.binding else {
            return Err(invalid(span));
        };
        let drops = body.blocks.iter().flat_map(|block| &block.statements).filter(|row|
            matches!(row.op, ROp::Drop { owner: actual } if actual == owner || actual == allocation)).count();
        if !self.completed || self.region.is_some() || !self.post_seen || drops != 1 {
            return Err(invalid(span));
        }
        Ok(())
    }
}

impl Builder<'_, '_> {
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
        let Some(expected) = state.plan.outer.as_ref().filter(|outer| outer.root == root) else {
            return Ok(());
        };
        let block = self.current(span)?;
        let rows = &self.body.blocks[block.0].statements;
        let (ty, _) = self.partial_resource_types(owner, span)?;
        if state.outer.binding.is_some()
            || state.outer.region.is_some()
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
            .outer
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
            state.plan.outer.is_some() && state.plan.carrier().statement == statement
        }) {
            return Ok(());
        }
        self.sync_dead();
        let state = self
            .mixed_loop_cleanup
            .as_ref()
            .ok_or_else(|| invalid(span))?;
        let expected = state.plan.outer.as_ref().ok_or_else(|| invalid(span))?;
        let Some((_, owner)) = state.outer.binding else {
            return Err(invalid(span));
        };
        let preheader = self.current(span)?;
        let blocks = [header, body, finished, exit];
        let first_extra = self.body.blocks.len();
        if state.outer.region.is_some()
            || state.outer.completed
            || state.outer.post_seen
            || self.bindings.get(&expected.root) != Some(&owner)
            || self.dead.contains(&expected.root)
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
        self.mixed_loop_cleanup
            .as_mut()
            .ok_or_else(|| invalid(span))?
            .outer
            .region = Some(Region {
            header,
            body,
            finished,
            exit,
            first_extra,
        });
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
        let Some(expected) = state
            .plan
            .outer
            .as_ref()
            .filter(|_| state.plan.carrier().statement == statement)
        else {
            return Ok(());
        };
        let Some(region) = state.outer.region.as_ref() else {
            return Err(invalid(span));
        };
        let Some((allocation, owner)) = state.outer.binding else {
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
        if state.outer.completed
            || state.outer.post_seen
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
        for block in &actual {
            let row = blocks.get(block.0).ok_or_else(|| invalid(span))?;
            if row.statements.iter().any(|stmt| {
                stmt.op
                    .operands()
                    .iter()
                    .chain(&stmt.results)
                    .any(|slot| slots.contains(slot))
            }) || row.view.is_some_and(|view| slots.contains(&view))
                || row.pinned.iter().any(|slot| slots.contains(slot))
                || row.terminator.as_ref().is_some_and(|(term, _)| {
                    term.operands().iter().any(|slot| slots.contains(slot))
                        || matches!(
                            term,
                            RTerm::Return(_)
                                | RTerm::BorrowReturn { .. }
                                | RTerm::RangeReturn { .. }
                        )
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
        let state = self
            .mixed_loop_cleanup
            .as_mut()
            .ok_or_else(|| invalid(span))?;
        state.outer.region = None;
        state.outer.completed = true;
        Ok(())
    }

    pub(super) fn begin_invariant_outer_post(
        &mut self,
        point: UnitDropPoint,
        selected: &[(usize, UnitDropTarget, Span)],
    ) -> Result<Option<PostEmission>, LoweringError> {
        let Some(state) = self.mixed_loop_cleanup.as_ref() else {
            return Ok(None);
        };
        let Some(expected) = state.plan.outer.as_ref() else {
            return Ok(None);
        };
        let matching: Vec<_> = selected
            .iter()
            .copied()
            .filter(|(_, target, _)| *target == expected.post.target())
            .collect();
        if point != expected.post.point() {
            return if matching.is_empty() {
                Ok(None)
            } else {
                Err(invalid(self.inputs.span))
            };
        }
        self.sync_dead();
        let state = self
            .mixed_loop_cleanup
            .as_ref()
            .ok_or_else(|| invalid(self.inputs.span))?;
        let expected = state
            .plan
            .outer
            .as_ref()
            .ok_or_else(|| invalid(self.inputs.span))?;
        let Some((_, owner)) = state.outer.binding else {
            return Err(invalid(self.inputs.span));
        };
        let [(ordinal, _, origin)] = matching.as_slice() else {
            return Err(invalid(self.inputs.span));
        };
        if !state.outer.completed
            || state.outer.region.is_some()
            || state.outer.post_seen
            || self.bindings.get(&expected.root) != Some(&owner)
            || self.dead.contains(&expected.root)
            || *ordinal != expected.ordinal
            || *origin != expected.marker
            || self.caller_drop_facts().get(*ordinal) != Some(&expected.post)
        {
            return Err(invalid(self.inputs.span));
        }
        let block = self.current(self.inputs.span)?;
        Ok(Some(PostEmission {
            block,
            start: self.body.blocks[block.0].statements.len(),
            owner,
            origin: *origin,
        }))
    }

    pub(super) fn finish_invariant_outer_post(
        &mut self,
        receipt: Option<PostEmission>,
    ) -> Result<(), LoweringError> {
        let Some(receipt) = receipt else {
            return Ok(());
        };
        let rows = self.body.blocks[receipt.block.0]
            .statements
            .get(receipt.start..)
            .ok_or_else(|| invalid(receipt.origin))?;
        let mut drops = rows
            .iter()
            .filter(|row| matches!(row.op, ROp::Drop { owner } if owner == receipt.owner));
        if self.current(receipt.origin)? != receipt.block
            || !drops.next().is_some_and(|row| {
                row.span == receipt.origin
                    && row.results.is_empty()
                    && row.loop_tag.is_none()
                    && row.fresh_loop_tag.is_none()
                    && row.loan_tag.is_none()
            })
            || drops.next().is_some()
        {
            return Err(invalid(receipt.origin));
        }
        self.mixed_loop_cleanup
            .as_mut()
            .ok_or_else(|| invalid(receipt.origin))?
            .outer
            .post_seen = true;
        Ok(())
    }
}
