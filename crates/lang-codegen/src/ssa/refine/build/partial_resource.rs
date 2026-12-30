//! Physical conditional owner materialization for a validated named-resource receipt.
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    source::Span,
};

use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, FunctionId, Ownership, SsaTypeId, SsaTypeKind},
    refine::body::{BlockRef, ROp, RTerm, Slot},
};

use super::Builder;

mod cleanup;
pub(super) mod guarded_complementary;
mod sequential_close;
use optional_owner::OwnerPredecessors;

pub(super) mod nullable_lexical;
pub(super) mod optional_owner;
mod when_join;

pub(super) mod mixed_loop_emission;
pub(in crate::ssa) mod mixed_loop_input;

/// One carrier slot, discharged on exactly one real normal exit per path.
#[derive(Clone, Copy)]
pub(super) struct PartialResourceCarrier {
    slot: Slot,
    first_drop: Option<Slot>,
    point: UnitDropPoint,
    ordinary: Option<(UnitSymbolId, Span)>,
}

#[derive(Clone, Copy)]
pub(in crate::ssa) struct PartialResourceEarlyInput {
    pub(in crate::ssa) control: lang_frontend::type_checking::UnitExpressionId,
    pub(in crate::ssa) point: UnitDropPoint,
}

pub(super) struct PartialResourceEarlyFlow {
    split: BlockRef,
    early: BlockRef,
    skip: BlockRef,
    late: Option<BlockRef>,
    emitted: bool,
}

#[derive(Clone, Copy)]
pub(in crate::ssa) struct PartialResourceEdgeContract {
    pub(in crate::ssa) root: UnitSymbolId,
    pub(in crate::ssa) absent_arm: usize,
    pub(in crate::ssa) callee: FunctionId,
    pub(in crate::ssa) consumes_receiver: bool,
    pub(in crate::ssa) propagation: Option<(lang_frontend::type_checking::UnitExpressionId, Span)>,
    pub(in crate::ssa) call_span: Span,
    pub(in crate::ssa) point: UnitDropPoint,
    pub(in crate::ssa) inline_carrier: Option<SsaTypeId>,
    pub(in crate::ssa) ordinary: Option<(UnitSymbolId, Span)>,
}

#[derive(Clone, Copy)]
pub(in crate::ssa) struct ResourceMoveEdge {
    pub(in crate::ssa) root: UnitSymbolId,
    pub(in crate::ssa) absent_arm: usize,
    pub(in crate::ssa) callee: FunctionId,
    pub(in crate::ssa) consumes_receiver: bool,
    pub(in crate::ssa) propagation: Option<(lang_frontend::type_checking::UnitExpressionId, Span)>,
    pub(in crate::ssa) call_span: Span,
}

impl PartialResourceEdgeContract {
    fn move_edge(self) -> ResourceMoveEdge {
        ResourceMoveEdge {
            root: self.root,
            absent_arm: self.absent_arm,
            callee: self.callee,
            consumes_receiver: self.consumes_receiver,
            propagation: self.propagation,
            call_span: self.call_span,
        }
    }
}

impl Builder<'_, '_> {
    // Check the pair on the unchanged join before materializing either carrier.
    pub(super) fn check_complementary_resource_pair(
        &self,
        proof: super::super::PartialResourceInput<'_>,
        entries: [BlockRef; 2],
        exits: &[BlockRef],
        join: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some((_, secondary)) = proof
            .additional
            .filter(|_| proof.additional_control.is_none())
        else {
            return Ok(());
        };
        let primary = proof.edge;
        if primary.absent_arm == secondary.absent_arm {
            return Ok(());
        }
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        if proof.reinit.is_some()
            || proof.early.is_some()
            || primary.absent_arm >= 2
            || secondary.absent_arm >= 2
            || primary.consumes_receiver
            || secondary.consumes_receiver
            || primary.propagation.is_some()
            || secondary.propagation.is_some()
            || primary.inline_carrier.is_some()
            || secondary.inline_carrier.is_some()
            || primary.root == secondary.root
            || primary.call_span == secondary.call_span
            || primary.point != secondary.point
            || primary.ordinary != secondary.ordinary
            || primary.ordinary.is_some() == proof.complementary_peer_drops.is_some()
            || proof
                .complementary_peer_drops
                .is_some_and(|rows| !matches!(rows.len(), 2 | 3))
            || entries[0] == entries[1]
            || exits != entries
            || self.current(span)? != join
        {
            return Err(invalid());
        }
        for &block in exits {
            let edge = self.body.blocks.get(block.0).ok_or_else(invalid)?;
            if !matches!(&edge.terminator, Some((RTerm::Goto(target), _)) if *target == join) {
                return Err(invalid());
            }
        }
        let first = self
            .bindings
            .get(&primary.root)
            .copied()
            .ok_or_else(invalid)?;
        let second = self
            .bindings
            .get(&secondary.root)
            .copied()
            .ok_or_else(invalid)?;
        if first == second {
            return Err(invalid());
        }
        #[cfg(feature = "e2-two-source-test-support")]
        if let Some((factory, authored)) = proof.factory_call {
            // The actual local declaration has one non-emitting Alias
            // (local_variable). Authenticate that precise binding and its
            // unique zero-argument direct factory operand, not the layout.
            let mut bindings = self
                .body
                .blocks
                .iter()
                .flat_map(|block| block.statements.iter())
                .filter(|statement| statement.results.as_slice() == [first]);
            let binding = bindings.next().ok_or_else(invalid)?;
            let ROp::Alias { source } = binding.op else {
                return Err(invalid());
            };
            if bindings.next().is_some()
                || source == first
                || binding.span.source_id() != authored.source_id()
                || binding.span.start() > authored.start()
                || binding.span.end() < authored.end()
                || self.body.slots.get(source.0) != self.body.slots.get(first.0)
            {
                return Err(invalid());
            }
            let mut actual = self
                .body
                .blocks
                .iter()
                .flat_map(|block| block.statements.iter())
                .filter(|statement| statement.results.as_slice() == [source]);
            let row = actual.next().ok_or_else(invalid)?;
            if actual.next().is_some()
                || row.span != authored
                || !matches!(&row.op,ROp::DirectCall{callee,receiver:None,arguments} if *callee==factory&&arguments.is_empty())
            {
                return Err(invalid());
            }
        }
        for (column, owner) in [(primary, first), (secondary, second)] {
            let edge = column.move_edge();
            if !self.partial_resource_delivery(edge, owner, entries[edge.absent_arm], span)?
                || self.partial_resource_delivery(
                    edge,
                    owner,
                    entries[1 - edge.absent_arm],
                    span,
                )?
            {
                return Err(invalid());
            }
        }
        Ok(())
    }

    pub(super) fn attach_partial_resource_column(
        &self,
        carrier: &mut PartialResourceCarrier,
        second: PartialResourceCarrier,
        span: Span,
    ) -> Result<(), LoweringError> {
        if carrier.slot == second.slot
            || carrier.point != second.point
            || carrier.ordinary != second.ordinary
            || carrier.first_drop.is_some()
            || second.first_drop.is_some()
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        carrier.first_drop = Some(second.slot);
        Ok(())
    }

    pub(super) fn begin_partial_resource_early(
        &mut self,
        blocks: [BlockRef; 2],
        span: Span,
    ) -> Result<(), LoweringError> {
        if self
            .partial_resource_carrier
            .is_none_or(|carrier| carrier.first_drop.is_some())
            || self.partial_resource_reinit.is_some()
            || self.partial_resource_consumed
            || self.partial_resource_early.is_some()
            || blocks[0] == blocks[1]
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        self.partial_resource_early = Some(PartialResourceEarlyFlow {
            split: self.current(span)?,
            early: blocks[0],
            skip: blocks[1],
            late: None,
            emitted: false,
        });
        Ok(())
    }

    pub(super) fn seal_partial_resource_early(
        &mut self,
        predecessors: &[BlockRef],
        join: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let flow = self.partial_resource_early.as_mut().ok_or_else(invalid)?;
        let split = self.body.blocks.get(flow.split.0).ok_or_else(invalid)?;
        let early = self.body.blocks.get(flow.early.0).ok_or_else(invalid)?;
        let skip = self.body.blocks.get(flow.skip.0).ok_or_else(invalid)?;
        if !flow.emitted
            || flow.late.is_some()
            || predecessors != [flow.skip]
            || !matches!(&split.terminator, Some((RTerm::Branch { when_true, when_false, .. }, _))
                if [*when_true, *when_false] == [flow.early, flow.skip])
            || !matches!(&early.terminator, Some((RTerm::Return(None), _)))
            || !matches!(&skip.terminator, Some((RTerm::Goto(target), _)) if *target == join)
        {
            return Err(invalid());
        }
        flow.late = Some(join);
        Ok(())
    }

    pub(super) fn maybe_finish_partial_resource(
        &mut self,
        point: UnitDropPoint,
        span: Span,
    ) -> Result<bool, LoweringError> {
        let Some(mut carrier) = self.partial_resource_carrier else {
            return Ok(false);
        };
        if let UnitDropPoint::ControlTransfer(id) = point
            && self
                .inputs
                .partial_resource
                .and_then(|proof| proof.late_peer_errors)
                .is_some_and(|rows| rows.iter().any(|(at, _)| *at == id))
        {
            // Result propagation emits the verified flat rows first, then a
            // drop of this carrier on Err only. Keep the carrier on the Ok edge.
            return Ok(false);
        }
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        if let Some(input) = self.inputs.partial_resource
            && input
                .suffix_errors
                .is_some_and(|points| points.contains(&point))
        {
            if !input.carrier_first
                || self.partial_resource_consumed
                || carrier.point != input.edge.point
                || carrier.first_drop.is_some()
            {
                return Err(invalid());
            }
            // Emit these exact Err paths without consuming the state used by
            // the corresponding successful continuation.
            carrier.point = point;
            self.finish_partial_resource_carrier(carrier, point, span)?;
            return Ok(true);
        }
        if self.finish_second_close_error(carrier, point, span)? {
            return Ok(true);
        }
        if let Some(input) = self.inputs.partial_resource.and_then(|proof| proof.early) {
            let block = self.current(span)?;
            let flow = self.partial_resource_early.as_mut().ok_or_else(invalid)?;
            if input.point == point {
                if flow.emitted || flow.late.is_some() || block != flow.early {
                    return Err(invalid());
                }
                flow.emitted = true;
                carrier.point = point;
                self.finish_partial_resource_carrier(carrier, point, span)?;
                return Ok(true);
            }
            if !flow.emitted || flow.late != Some(block) {
                return Err(invalid());
            }
            self.partial_resource_early = None;
        }
        self.finish_partial_resource_carrier(carrier, point, span)?;
        self.partial_resource_carrier = None;
        self.partial_resource_consumed = true;
        Ok(true)
    }

    /// Invoked after join_views has fixed both actual outgoing edges. The bounded
    /// source proof permits no control in either branch, so entry == actual exit.
    pub(super) fn form_partial_resource_carrier(
        &mut self,
        proof: PartialResourceEdgeContract,
        entries: [BlockRef; 2],
        exits: &[BlockRef],
        join: BlockRef,
        span: Span,
    ) -> Result<PartialResourceCarrier, LoweringError> {
        if !matches!(proof.point, UnitDropPoint::ControlTransfer(_))
            || proof.ordinary.is_some_and(|(owner, _)| proof.root == owner)
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        let slot = self.form_checked_resource_join_slot(
            proof.move_edge(),
            proof.inline_carrier,
            entries,
            exits,
            join,
            span,
        )?;
        Ok(PartialResourceCarrier {
            slot,
            first_drop: None,
            point: proof.point,
            ordinary: proof.ordinary,
        })
    }

    // Form one affine SSA slot on both proven edges. Selecting a cleanup
    // point and discharging that slot are obligations of the outer route.
    pub(super) fn form_checked_resource_join_slot(
        &mut self,
        proof: ResourceMoveEdge,
        inline_carrier: Option<SsaTypeId>,
        entries: [BlockRef; 2],
        exits: &[BlockRef],
        join: BlockRef,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let Some(&owner) = self.bindings.get(&proof.root) else {
            return Err(invalid());
        };
        let retained_arm = match proof.absent_arm {
            0 => 1,
            1 => 0,
            _ => return Err(invalid()),
        };
        let [absent_exit, retained_exit] = [exits.get(proof.absent_arm), exits.get(retained_arm)];
        let (Some(&absent_exit), Some(&retained_exit)) = (absent_exit, retained_exit) else {
            return Err(invalid());
        };
        if entries[0] == entries[1]
            || exits.len() != 2
            || self.current(span)? != join
            || retained_exit != entries[retained_arm]
        {
            return Err(invalid());
        }
        let nullable = match inline_carrier {
            None => self.partial_resource_types(owner, span)?.1,
            Some(nullable) => {
                let Some(SsaTypeKind::InlineNullable { inner, .. }) =
                    self.types.ssa_types.get(nullable.index())
                else {
                    return Err(invalid());
                };
                if !proof.consumes_receiver
                    || proof.propagation.is_none()
                    || inner.module() != nullable.module()
                    || self.body.slots.get(owner.0) != Some(&EntityType::Value(*inner))
                    || !matches!(
                        self.types.ssa_types.get(inner.index()),
                        Some(SsaTypeKind::Aggregate {
                            ownership: Ownership::MoveOnly,
                            ..
                        })
                    )
                {
                    return Err(invalid());
                }
                nullable
            }
        };
        for &block in exits {
            let edge = self.body.blocks.get(block.0).ok_or_else(invalid)?;
            if !matches!(&edge.terminator, Some((RTerm::Goto(target), _)) if *target == join) {
                return Err(invalid());
            }
        }
        if let Some((_, propagation_span)) = proof.propagation {
            self.check_partial_resource_result_edges(
                proof,
                owner,
                entries[proof.absent_arm],
                absent_exit,
                propagation_span,
                span,
            )?;
        } else if absent_exit != entries[proof.absent_arm]
            || !self.partial_resource_delivery(proof, owner, absent_exit, span)?
        {
            return Err(invalid());
        }
        if self.partial_resource_delivery(proof, owner, retained_exit, span)? {
            return Err(invalid());
        }
        OwnerPredecessors {
            consumed: absent_exit,
            retained: retained_exit,
        }
        .materialize(
            &mut self.body,
            self.types.ssa_types,
            owner,
            nullable,
            join,
            span,
        )
    }

    /// Replace only the exact normal-return drop sequence: ordinary owner first,
    /// then the sealed resource carrier. No exit, failure or Abort is synthesized.
    pub(super) fn late_peer_error_carrier(
        &self,
        point: UnitDropPoint,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let proof = self.inputs.partial_resource.ok_or_else(invalid)?;
        let carrier = self.partial_resource_carrier.ok_or_else(invalid)?;
        let UnitDropPoint::ControlTransfer(at) = point else {
            return Err(invalid());
        };
        if self.partial_resource_consumed
            || carrier.first_drop.is_some()
            || carrier.ordinary.is_some()
            || carrier.point == point
            || proof.additional.is_some()
            || proof.early.is_some()
            || proof.edge.inline_carrier.is_none()
            || self.inputs.when_resource.is_some()
            || !proof
                .late_peer_errors
                .is_some_and(|rows| rows.iter().any(|(id, _)| *id == at))
        {
            return Err(invalid());
        }
        Ok(carrier.slot)
    }
}
#[derive(Clone, Copy)]
pub(in crate::ssa) struct ReinitResourceInput {
    pub(in crate::ssa) control: lang_frontend::type_checking::UnitExpressionId,
    pub(in crate::ssa) replacement_arm: usize,
    pub(in crate::ssa) assignment: Span,
    pub(in crate::ssa) formation: Span,
}

pub(super) struct PartialReinitCarrier {
    slot: Slot,
    join: BlockRef,
    entries: [BlockRef; 2],
}

impl Builder<'_, '_> {
    pub(super) fn form_partial_reinit_inner(
        &mut self,
        proof: PartialResourceEdgeContract,
        reinit: ReinitResourceInput,
        entries: [BlockRef; 2],
        exits: &[BlockRef],
        join: BlockRef,
        span: Span,
    ) -> Result<PartialReinitCarrier, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        if self.current(span)? != join
            || entries[0] == entries[1]
            || exits != entries
            || reinit.replacement_arm > 1
        {
            return Err(invalid());
        }
        let owner = *self.bindings.get(&proof.root).ok_or_else(invalid)?;
        let (inner, nullable) = self.partial_resource_types(owner, span)?;
        for (arm, block) in entries.into_iter().enumerate() {
            let edge = self.body.blocks.get(block.0).ok_or_else(invalid)?;
            if !matches!(&edge.terminator, Some((RTerm::Goto(target), _)) if *target == join) {
                return Err(invalid());
            }
            let mut writes = edge
                .statements
                .iter()
                .enumerate()
                .filter_map(|(index, stmt)| match &stmt.op {
                    ROp::Alias { source } if stmt.results.as_slice() == [owner] => {
                        Some((index, stmt, *source))
                    }
                    _ => None,
                });
            match (arm == reinit.replacement_arm, writes.next()) {
                (false, None) => {}
                (true, Some((index, write, new)))
                    if new != owner
                        && write.span == reinit.assignment
                        && self.body.slots.get(new.0) == Some(&EntityType::Value(inner))
                        && writes.next().is_none() =>
                {
                    let mut formation = edge.statements[..index]
                        .iter()
                        .filter(|stmt| stmt.results.as_slice() == [new]);
                    if !formation.next().is_some_and(|stmt| {
                        matches!(stmt.op, ROp::HeapAllocate { owner, .. } if owner == inner)
                            && stmt.span == reinit.formation
                    }) || formation.next().is_some()
                    {
                        return Err(invalid());
                    }
                }
                _ => return Err(invalid()),
            }
        }
        let slot = OwnerPredecessors {
            consumed: entries[1 - reinit.replacement_arm],
            retained: entries[reinit.replacement_arm],
        }
        .materialize(
            &mut self.body,
            self.types.ssa_types,
            owner,
            nullable,
            join,
            span,
        )?;
        Ok(PartialReinitCarrier {
            slot,
            join,
            entries,
        })
    }

    pub(super) fn form_partial_reinit_outer(
        &mut self,
        proof: PartialResourceEdgeContract,
        prepared: PartialReinitCarrier,
        entries: [BlockRef; 2],
        exits: &[BlockRef],
        join: BlockRef,
        span: Span,
    ) -> Result<PartialResourceCarrier, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        if self.current(span)? != join
            || proof.absent_arm > 1
            || entries[0] == entries[1]
            || exits.len() != 2
            || !matches!(proof.point, UnitDropPoint::ControlTransfer(_))
            || proof.ordinary.is_some_and(|(owner, _)| proof.root == owner)
        {
            return Err(invalid());
        }
        let moved = proof.absent_arm;
        let retained = 1 - moved;
        if exits[moved] != prepared.join || exits[retained] != entries[retained] {
            return Err(invalid());
        }
        for block in exits {
            if !matches!(self.body.blocks.get(block.0).and_then(|row| row.terminator.as_ref()),
                Some((RTerm::Goto(target), _)) if *target == join)
            {
                return Err(invalid());
            }
        }
        let owner = *self.bindings.get(&proof.root).ok_or_else(invalid)?;
        let (_, nullable) = self.partial_resource_types(owner, span)?;
        if self.body.slots.get(prepared.slot.0) != Some(&EntityType::Value(nullable)) {
            return Err(invalid());
        }
        let branch = self.body.blocks.get(entries[moved].0).ok_or_else(invalid)?;
        if !matches!(&branch.terminator,
            Some((RTerm::Branch { when_true, when_false, .. }, _))
                if [*when_true, *when_false] == prepared.entries)
            || !self.partial_resource_delivery(proof.move_edge(), owner, entries[moved], span)?
            || self.partial_resource_delivery(proof.move_edge(), owner, entries[retained], span)?
        {
            return Err(invalid());
        }
        let slot = self.body.slot(EntityType::Value(nullable));
        // The nested result is already nullable. Alias consumes that actual
        // carrier; wrapping it would be a different and invalid owner type.
        self.body.assign_partial_resource_edge(
            exits[moved],
            ROp::Alias {
                source: prepared.slot,
            },
            slot,
            span,
        );
        self.body.assign_partial_resource_edge(
            exits[retained],
            ROp::NullableWrap { nullable, owner },
            slot,
            span,
        );
        Ok(PartialResourceCarrier {
            slot,
            first_drop: None,
            point: proof.point,
            ordinary: proof.ordinary,
        })
    }

    fn partial_resource_types(
        &self,
        owner: Slot,
        span: Span,
    ) -> Result<(SsaTypeId, SsaTypeId), LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let Some(&EntityType::Value(inner)) = self.body.slots.get(owner.0) else {
            return Err(invalid());
        };
        if !matches!(
            self.types.ssa_types.get(inner.index()),
            Some(SsaTypeKind::HeapOwner { .. })
        ) {
            return Err(invalid());
        }
        let index = self
            .types
            .ssa_types
            .iter()
            .position(|kind| kind == &SsaTypeKind::NullableHandle { inner })
            .ok_or_else(invalid)?;
        Ok((
            inner,
            SsaTypeId {
                module: inner.module(),
                index,
            },
        ))
    }

    fn check_partial_resource_result_edges(
        &self,
        proof: ResourceMoveEdge,
        owner: Slot,
        entry: BlockRef,
        success: BlockRef,
        propagation_span: Span,
        span: Span,
    ) -> Result<(), LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        if !proof.consumes_receiver || entry == success {
            return Err(invalid());
        }
        let source = self.body.blocks.get(entry.0).ok_or_else(invalid)?;
        let Some((
            RTerm::Branch {
                when_true,
                when_false,
                ..
            },
            branch_span,
        )) = &source.terminator
        else {
            return Err(invalid());
        };
        if *when_true != success || when_true == when_false || *branch_span != propagation_span {
            return Err(invalid());
        }
        let mut calls = source.statements.iter().filter(|stmt| {
            matches!(&stmt.op, ROp::DirectCall { receiver: Some(slot), .. } if *slot == owner)
        });
        let call = calls.next().ok_or_else(invalid)?;
        if calls.next().is_some()
            || call.span != proof.call_span
            || !matches!(&call.op, ROp::DirectCall { callee, arguments, .. }
                if *callee == proof.callee && arguments.len() <= 1)
        {
            return Err(invalid());
        }
        let [result] = call.results.as_slice() else {
            return Err(invalid());
        };
        let error = self.body.blocks.get(when_false.0).ok_or_else(invalid)?;
        if !matches!(&error.terminator, Some((RTerm::Return(Some(returned)), at))
            if returned == result && *at == propagation_span)
            || !source.statements.iter().any(|stmt| {
                stmt.span == propagation_span
                    && matches!(stmt.op, ROp::TaggedDiscriminant { owner } if owner == *result)
            })
        {
            return Err(invalid());
        }
        Ok(())
    }

    fn partial_resource_delivery(
        &self,
        proof: ResourceMoveEdge,
        owner: Slot,
        block: BlockRef,
        span: Span,
    ) -> Result<bool, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let edge = self.body.blocks.get(block.0).ok_or_else(invalid)?;
        let mut deliveries = edge.statements.iter().filter_map(|stmt| match &stmt.op {
            ROp::DirectCall {
                callee,
                receiver,
                arguments,
            } if if proof.consumes_receiver {
                *receiver == Some(owner) && (proof.propagation.is_some() || arguments.is_empty())
            } else {
                receiver.is_none() && arguments.as_slice() == [owner]
            } =>
            {
                Some((stmt, *callee))
            }
            _ => None,
        });
        match deliveries.next() {
            None => Ok(false),
            Some((stmt, callee))
                if callee == proof.callee
                    && stmt.span == proof.call_span
                    && stmt.results.is_empty()
                    && deliveries.next().is_none() =>
            {
                Ok(true)
            }
            Some(_) => Err(invalid()),
        }
    }
}

#[derive(Clone, Copy)]
pub(in crate::ssa) struct LoopResourceInput {
    pub(in crate::ssa) statement: lang_frontend::type_checking::UnitStatementId,
    pub(in crate::ssa) body: lang_frontend::type_checking::UnitStatementId,
    pub(in crate::ssa) cleanup: UnitDropPoint,
    pub(in crate::ssa) condition: lang_frontend::type_checking::UnitExpressionId,
    pub(in crate::ssa) control: lang_frontend::type_checking::UnitExpressionId,
    pub(in crate::ssa) formed: lang_frontend::type_checking::UnitExpressionId,
    pub(in crate::ssa) original: Span,
    pub(in crate::ssa) formation_span: Span,
    pub(in crate::ssa) resource: lang_frontend::type_checking::UnitTypeId,
    pub(in crate::ssa) edge: ResourceMoveEdge,
}

#[derive(Clone, Copy)]
pub(super) enum LoopResourcePhase {
    Idle,
    Entered {
        header: BlockRef,
    },
    Formed {
        header: BlockRef,
        original: Slot,
    },
    Joined {
        header: BlockRef,
        original: Slot,
        carrier: Slot,
    },
    Discharged {
        header: BlockRef,
        block: BlockRef,
    },
    Closed,
}

impl Builder<'_, '_> {
    pub(super) fn enter_loop_resource(
        &mut self,
        statement: lang_frontend::type_checking::UnitStatementId,
        condition: lang_frontend::type_checking::UnitExpressionId,
        body: lang_frontend::ast::StatementId,
        [header, body_block, exit]: [BlockRef; 3],
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(proof) = self
            .inputs
            .loop_resource
            .filter(|proof| proof.statement == statement)
        else {
            return Ok(());
        };
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        if !matches!(self.loop_resource, LoopResourcePhase::Idle)
            || proof.body.source_unit() != self.inputs.source_unit
            || proof.body.statement() != body
            || proof.cleanup != UnitDropPoint::AfterStatement(proof.body)
            || proof.condition != condition
            || self.current(span)? != body_block
            || self.bindings.contains_key(&proof.edge.root)
            || !matches!(self.body.blocks.get(header.0).and_then(|row| row.terminator.as_ref()),
                Some((RTerm::Branch { when_true, when_false, .. }, _))
                    if [*when_true, *when_false] == [body_block, exit])
        {
            return Err(invalid());
        }
        self.loop_resource = LoopResourcePhase::Entered { header };
        Ok(())
    }

    pub(super) fn form_loop_resource_binding(
        &mut self,
        formed: lang_frontend::type_checking::UnitExpressionId,
        root: UnitSymbolId,
        name: Span,
        value: Slot,
        original: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        self.bind_invariant_outer_birth(formed, root, name, value, original, span)?;
        self.bind_mixed_peer_birth(formed, root, name, value, original, span)?;
        let Some(proof) = self
            .inputs
            .loop_resource
            .filter(|proof| proof.edge.root == root)
        else {
            return Ok(());
        };
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let LoopResourcePhase::Entered { header } = self.loop_resource else {
            return Err(invalid());
        };
        let block = self.current(span)?;
        let (owner, _) = self.partial_resource_types(original, span)?;
        let rows = &self.body.blocks[block.0].statements;
        if formed != proof.formed
            || name != proof.original
            || original == value
            || self.bindings.get(&root) != Some(&original)
            || !matches!(rows.last(), Some(alias) if matches!(alias.op, ROp::Alias { source } if source == value)
                && alias.results.as_slice() == [original])
            || rows
                .iter()
                .filter(|row| row.results.as_slice() == [value])
                .count()
                != 1
            || !rows.iter().any(|row| {
                row.results.as_slice() == [value]
                    && matches!(row.op, ROp::HeapAllocate { owner: ty, .. } if ty == owner)
                    && row.span == proof.formation_span
            })
        {
            return Err(invalid());
        }
        self.loop_resource = LoopResourcePhase::Formed { header, original };
        Ok(())
    }

    pub(super) fn join_loop_resource(
        &mut self,
        proof: LoopResourceInput,
        entries: [BlockRef; 2],
        exits: &[BlockRef],
        join: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let LoopResourcePhase::Formed { header, original } = self.loop_resource else {
            return Err(invalid());
        };
        if self.bindings.get(&proof.edge.root) != Some(&original)
            || self.loops.last().is_none_or(|frame| {
                frame.statement != proof.statement || frame.continue_target != header
            })
        {
            return Err(invalid());
        }
        self.verify_retained_callback(entries, exits, original, span)?;
        let carrier =
            self.form_checked_resource_join_slot(proof.edge, None, entries, exits, join, span)?;
        self.loop_resource = LoopResourcePhase::Joined {
            header,
            original,
            carrier,
        };
        self.bind_invariant_outer_split_join(join, span)?;
        Ok(())
    }

    pub(super) fn finish_loop_resource_body(
        &mut self,
        point: UnitDropPoint,
    ) -> Result<(), LoweringError> {
        let Some(proof) = self
            .inputs
            .loop_resource
            .filter(|proof| proof.cleanup == point)
        else {
            return Ok(());
        };
        let span = self.statement_span(proof.body.statement())?;
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let LoopResourcePhase::Joined {
            header,
            original,
            carrier,
        } = self.loop_resource
        else {
            return Err(invalid());
        };
        let block = self.current(span)?;
        if !self.collect_drops(point).is_empty()
            || self.bindings.get(&proof.edge.root) != Some(&original)
            || self.loops.last().is_none_or(|frame| {
                frame.statement != proof.statement || frame.continue_target != header
            })
        {
            return Err(invalid());
        }
        self.push(ROp::Drop { owner: carrier }, Vec::new(), span)?;
        self.bindings.remove(&proof.edge.root);
        self.loop_resource = LoopResourcePhase::Discharged { header, block };
        Ok(())
    }

    pub(super) fn close_loop_resource_backedge(
        &mut self,
        statement: lang_frontend::type_checking::UnitStatementId,
        block: BlockRef,
        target: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(proof) = self
            .inputs
            .loop_resource
            .filter(|proof| proof.statement == statement)
        else {
            return Ok(());
        };
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        if !matches!(self.loop_resource, LoopResourcePhase::Discharged { header, block: actual }
                if block == actual && target == header)
            || self.bindings.contains_key(&proof.edge.root)
            || !matches!(self.body.blocks.get(block.0).and_then(|row| row.terminator.as_ref()),
                Some((RTerm::Goto(header), _)) if *header == target)
        {
            return Err(invalid());
        }
        self.loop_resource = LoopResourcePhase::Closed;
        Ok(())
    }
}
