//! Physical two-level complementary joins for the sealed outer-guard receipt.
use super::*;
use crate::ssa::refine::{body::RefinedBody, build::when::PredecessorBranch};
use lang_frontend::type_checking::{BuiltinType, ParameterMode, UnitExpressionId};

#[derive(Clone, Copy)]
pub(in crate::ssa::refine::build) struct Outer {
    entries: [BlockRef; 2],
    owners: [Slot; 3],
}

#[derive(Clone, Copy)]
pub(in crate::ssa::refine::build) enum Phase {
    Idle,
    Outer(Outer),
    Inner {
        outer: Outer,
        entries: [BlockRef; 2],
    },
    Intermediate {
        outer: Outer,
        join: BlockRef,
        carrier: PartialResourceCarrier,
    },
    Final {
        outer: Outer,
        join: BlockRef,
        first: Slot,
        last: Slot,
    },
    Closed,
}

fn incoming(body: &RefinedBody, target: BlockRef) -> Vec<BlockRef> {
    body.blocks
        .iter()
        .enumerate()
        .filter_map(|(index, block)| {
            block
                .terminator
                .as_ref()
                .is_some_and(|(term, _)| term.successors().contains(&target))
                .then_some(BlockRef(index))
        })
        .collect()
}

fn exact_join(body: &RefinedBody, exits: [BlockRef; 2], join: BlockRef) -> bool {
    let actual = incoming(body, join);
    exits[0] != exits[1]
        && !exits.contains(&join)
        && actual.len() == 2
        && exits.iter().all(|exit| {
            actual.contains(exit)
                && matches!(
            body.blocks.get(exit.0).and_then(|block| block.terminator.as_ref()),
            Some((RTerm::Goto(target),_)) if *target==join)
        })
}

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn split_guarded_partial(
        &mut self,
        control: UnitExpressionId,
        condition: UnitExpressionId,
        entry: BlockRef,
        entries: [BlockRef; 2],
        has_else: bool,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(proof) = self
            .inputs
            .partial_resource
            .filter(|input| input.guarded.is_some())
        else {
            return Ok(());
        };
        let guard = proof
            .guarded
            .and_then(|(_, sealed)| sealed.guarded_complementary())
            .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let [first, sentinel, second] = guard.roots();
        let Some((secondary_type, secondary)) = proof.additional else {
            return Err(invalid());
        };
        if proof.edge.root != first
            || secondary.root != second
            || first == second
            || [first, second].contains(&sentinel)
            || proof.edge.ordinary.map(|(symbol, _)| symbol) != Some(sentinel)
            || proof.edge.ordinary != secondary.ordinary
            || proof.edge.point != secondary.point
            || proof.edge.absent_arm != 0
            || secondary.absent_arm != 1
            || proof.resource != secondary_type
            || proof.edge.inline_carrier.is_some()
            || secondary.inline_carrier.is_some()
            || proof.edge.consumes_receiver
            || secondary.consumes_receiver
            || proof.edge.propagation.is_some()
            || secondary.propagation.is_some()
            || proof.reinit.is_some()
            || proof.early.is_some()
            || proof.additional_control.is_some()
            || proof.carrier_first
            || proof.complementary_peer_drops.is_some()
            || proof.three_owner_normal_drops.is_some()
            || proof.second_close_error_drop.is_some()
            || proof.suffix_errors.is_some()
            || proof.late_peer_errors.is_some()
            || !proof.propagation_drops.is_empty()
            || self.inputs.when_resource.is_some()
            || self.inputs.nullable_lexical_resource.is_some()
            || self.inputs.loop_resource.is_some()
            || guard.outer() == proof.control
            || guard.selectors()[0] == guard.selectors()[1]
            || self.inputs.receiver.is_some()
            || self.inputs.static_self.is_some()
            || !self.inputs.substitutions.is_empty()
            || self.inputs.borrow_return.is_some()
            || self.inputs.carrier_return.is_some()
            || self.inputs.parameters.as_slice() != guard.selectors().as_slice()
            || self.inputs.modes.as_slice() != [ParameterMode::Borrow, ParameterMode::Borrow]
            || self.inputs.typed.types().builtin(BuiltinType::Unit) != Some(self.inputs.return_type)
            || guard.selectors().iter().any(|symbol| {
                symbol.source_unit() != self.inputs.source_unit
                    || self.inputs.typed.symbol_type(*symbol)
                        != self.inputs.typed.types().builtin(BuiltinType::Boolean)
            })
            || guard
                .roots()
                .iter()
                .any(|symbol| symbol.source_unit() != self.inputs.source_unit)
            || guard
                .conditions()
                .into_iter()
                .chain(guard.formations())
                .chain([guard.outer(), proof.control, guard.output()])
                .any(|id| id.source_unit() != self.inputs.source_unit)
            || !self
                .inputs
                .typed
                .call(guard.output())
                .is_some_and(|call| call.prints_line())
        {
            return Err(invalid());
        }
        let index = if control == guard.outer() && !has_else {
            0
        } else if control == proof.control && has_else {
            1
        } else {
            return Err(invalid());
        };
        if guard.conditions()[index] != condition
            || entries[0] == entries[1]
            || entries.contains(&entry)
        {
            return Err(invalid());
        }
        let Some(block) = self.body.blocks.get(entry.0) else {
            return Err(invalid());
        };
        let Some((
            RTerm::Branch {
                condition: actual,
                when_true,
                when_false,
            },
            at,
        )) = &block.terminator
        else {
            return Err(invalid());
        };
        let loan = *self
            .borrowed
            .get(&guard.selectors()[index])
            .ok_or_else(invalid)?;
        if *at != span
            || [*when_true, *when_false] != entries
            || incoming(&self.body, entries[0]) != [entry]
            || incoming(&self.body, entries[1]) != [entry]
            || block
                .statements
                .iter()
                .filter(|stmt| {
                    stmt.span == self.span(condition.expression())
                        && stmt.results == [*actual]
                        && matches!(stmt.op,ROp::ReadLoan{loan:read} if read==loan)
                })
                .count()
                != 1
        {
            return Err(invalid());
        }
        let owners = [
            *self.bindings.get(&first).ok_or_else(invalid)?,
            *self.bindings.get(&sentinel).ok_or_else(invalid)?,
            *self.bindings.get(&second).ok_or_else(invalid)?,
        ];
        if owners[0] == owners[1] || owners[0] == owners[2] || owners[1] == owners[2] {
            return Err(invalid());
        }
        if index == 0 && matches!(self.guarded_partial_phase, Phase::Idle) {
            // Each physical owner is the actual local binding of its sealed
            // constructor, not a same-type slot recovered by layout matching.
            let mut previous = None;
            for (owner, formation) in owners.into_iter().zip(guard.formations()) {
                let (inner, _) = self.partial_resource_types(owner, span)?;
                let [binding] = block
                    .statements
                    .iter()
                    .enumerate()
                    .filter(|(_, stmt)| stmt.results == [owner])
                    .collect::<Vec<_>>()[..]
                else {
                    return Err(invalid());
                };
                let ROp::Alias { source } = binding.1.op else {
                    return Err(invalid());
                };
                let [allocated] = block.statements[..binding.0]
                    .iter()
                    .enumerate()
                    .filter(|(_, stmt)| {
                        stmt.results == [source]
                            && stmt.span == self.span(formation.expression())
                            && matches!(stmt.op,ROp::HeapAllocate{owner:ty,..} if ty==inner)
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    return Err(invalid());
                };
                if previous.is_some_and(|index| index >= allocated.0) {
                    return Err(invalid());
                }
                previous = Some(binding.0);
            }
            self.guarded_partial_phase = Phase::Outer(Outer { entries, owners });
        } else if let Phase::Outer(outer) = self.guarded_partial_phase {
            if index != 1 || entry != outer.entries[0] || owners != outer.owners {
                return Err(invalid());
            }
            self.guarded_partial_phase = Phase::Inner { outer, entries };
        } else {
            return Err(invalid());
        }
        Ok(())
    }

    pub(in crate::ssa::refine::build) fn check_guarded_partial_predecessors(
        &self,
        control: UnitExpressionId,
        predecessors: &[PredecessorBranch],
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(proof) = self
            .inputs
            .partial_resource
            .filter(|input| input.guarded.is_some())
        else {
            return Ok(());
        };
        let guard = proof
            .guarded
            .and_then(|(_, sealed)| sealed.guarded_complementary())
            .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let [yes, no] = predecessors else {
            return Err(invalid());
        };
        let [first, sentinel, second] = guard.roots();
        if yes.block == no.block
            || yes.dead.contains(&sentinel)
            || no.dead.contains(&sentinel)
            || !yes.views.is_empty()
            || !no.views.is_empty()
        {
            return Err(invalid());
        }
        match self.guarded_partial_phase {
            Phase::Inner { entries, .. }
                if control == proof.control
                    && [yes.block, no.block] == entries
                    && yes.dead.contains(&first)
                    && !yes.dead.contains(&second)
                    && !no.dead.contains(&first)
                    && no.dead.contains(&second) =>
            {
                Ok(())
            }
            Phase::Intermediate { outer, join, .. }
                if control == guard.outer()
                    && yes.block == join
                    && no.block == outer.entries[1]
                    && yes.dead.contains(&first)
                    && yes.dead.contains(&second)
                    && !no.dead.contains(&first)
                    && !no.dead.contains(&second) =>
            {
                Ok(())
            }
            _ => Err(invalid()),
        }
    }

    pub(in crate::ssa::refine::build) fn join_guarded_partial(
        &mut self,
        control: UnitExpressionId,
        entries: [BlockRef; 2],
        exits: &[BlockRef],
        join: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(proof) = self
            .inputs
            .partial_resource
            .filter(|input| input.guarded.is_some())
        else {
            return Ok(());
        };
        let guard = proof
            .guarded
            .and_then(|(_, sealed)| sealed.guarded_complementary())
            .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let &[yes, no] = exits else {
            return Err(invalid());
        };
        if self.current(span)? != join
            || !self.active_views.is_empty()
            || self.partial_resource_carrier.is_some()
            || self.partial_resource_consumed
            || !exact_join(&self.body, [yes, no], join)
        {
            return Err(invalid());
        }
        match self.guarded_partial_phase {
            Phase::Inner {
                outer,
                entries: actual,
            } if control == proof.control && entries == actual => {
                // The existing ordinary pair check authenticates both exact
                // calls (and absence of the other root's call on each arm).
                self.check_complementary_resource_pair(proof, entries, exits, join, span)?;
                let (_, secondary) = proof.additional.ok_or_else(invalid)?;
                for (block, edge, owner) in [
                    (yes, proof.edge, outer.owners[0]),
                    (no, secondary, outer.owners[2]),
                ] {
                    let statements = &self.body.blocks[block.0].statements;
                    if !matches!(statements.as_slice(),[stmt] if stmt.span==edge.call_span
                        && stmt.results.is_empty() && matches!(&stmt.op,ROp::DirectCall{callee,receiver:None,arguments}
                            if *callee==edge.callee && arguments==&[owner]))
                    {
                        return Err(invalid());
                    }
                }
                let mut carrier =
                    self.form_partial_resource_carrier(proof.edge, entries, exits, join, span)?;
                let second =
                    self.form_partial_resource_carrier(secondary, entries, exits, join, span)?;
                self.attach_partial_resource_column(&mut carrier, second, span)?;
                self.guarded_partial_phase = Phase::Intermediate {
                    outer,
                    join,
                    carrier,
                };
            }
            Phase::Intermediate {
                outer,
                join: inner_join,
                carrier,
            } if control == guard.outer()
                && entries == outer.entries
                && yes == inner_join
                && no == entries[1] =>
            {
                let Some(second) = carrier.first_drop else {
                    return Err(invalid());
                };
                if !self.body.blocks[yes.0].statements.is_empty()
                    || !self.body.blocks[no.0].statements.is_empty()
                    || carrier.slot == second
                {
                    return Err(invalid());
                }
                let mut checked = [
                    (carrier.slot, outer.owners[0], None),
                    (second, outer.owners[2], None),
                ];
                for (slot, owner, ty) in &mut checked {
                    let (_, nullable) = self.partial_resource_types(*owner, span)?;
                    if self.body.slots.get(slot.0) != Some(&EntityType::Value(nullable)) {
                        return Err(invalid());
                    }
                    *ty = Some(nullable);
                }
                let [first, last] = checked.map(|(source, owner, nullable)| {
                    let nullable = nullable.expect("both guarded owner types authenticated");
                    let slot = self.body.slot(EntityType::Value(nullable));
                    self.body
                        .assign_partial_resource_edge(yes, ROp::Alias { source }, slot, span);
                    self.body.assign_partial_resource_edge(
                        no,
                        ROp::NullableWrap { nullable, owner },
                        slot,
                        span,
                    );
                    slot
                });
                self.partial_resource_carrier = Some(PartialResourceCarrier {
                    slot: first,
                    first_drop: Some(last),
                    ..carrier
                });
                self.guarded_partial_phase = Phase::Final {
                    outer,
                    join,
                    first,
                    last,
                };
            }
            _ => return Err(invalid()),
        }
        Ok(())
    }

    pub(super) fn finish_guarded_partial(
        &mut self,
        carrier: PartialResourceCarrier,
        point: UnitDropPoint,
        span: Span,
    ) -> Result<(), LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let proof = self.inputs.partial_resource.ok_or_else(invalid)?;
        let guard = proof
            .guarded
            .and_then(|(_, sealed)| sealed.guarded_complementary())
            .ok_or_else(invalid)?;
        let Phase::Final {
            outer,
            join,
            first,
            last,
        } = self.guarded_partial_phase
        else {
            return Err(invalid());
        };
        let Some((sentinel, origin)) = carrier.ordinary else {
            return Err(invalid());
        };
        let ordinary = *self.bindings.get(&sentinel).ok_or_else(invalid)?;
        if carrier.slot != first
            || carrier.first_drop != Some(last)
            || carrier.point != point
            || self.current(span)? != join
            || sentinel != guard.roots()[1]
            || ordinary != outer.owners[1]
            || [first, last].contains(&ordinary)
            || first == last
            || !matches!(self.collect_drops(point).as_slice(),[(_,UnitDropTarget::Named(actual),at)] if *actual==sentinel && *at==origin)
        {
            return Err(invalid());
        }
        let statements = &self.body.blocks[join.0].statements;
        let output = self.span(guard.output().expression());
        if statements
            .iter()
            .filter(|stmt| stmt.span == output && matches!(stmt.op, ROp::PrintString { .. }))
            .count()
            != 1
            || statements.iter().any(|stmt| {
                stmt.op.operands().iter().any(|operand| {
                    outer.owners.contains(operand) || [first, last].contains(operand)
                })
            })
        {
            return Err(invalid());
        }
        self.push(ROp::Drop { owner: last }, Vec::new(), span)?;
        let start = self.body.blocks[join.0].statements.len();
        self.drops_after_result_bindings(point)?;
        if self.current(span)? != join
            || !matches!(
                &self.body.blocks[join.0].statements[start..],[stmt] if stmt.span==origin && stmt.results.is_empty()
                    && matches!(stmt.op,ROp::Drop{owner} if owner==ordinary)
            )
        {
            return Err(invalid());
        }
        self.push(ROp::Drop { owner: first }, Vec::new(), span)?;
        self.guarded_partial_phase = Phase::Closed;
        Ok(())
    }

    pub(in crate::ssa::refine::build) fn guarded_partial_complete(&self) -> bool {
        matches!(
            (
                self.inputs
                    .partial_resource
                    .is_some_and(|proof| proof.guarded.is_some()),
                self.guarded_partial_phase
            ),
            (false, Phase::Idle) | (true, Phase::Closed)
        )
    }
}
