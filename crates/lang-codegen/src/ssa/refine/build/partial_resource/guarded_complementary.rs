//! Physical two-level complementary joins for the sealed outer-guard receipt.
mod third;
use super::*;
use crate::ssa::{
    lowering_support::string_literal,
    model::LoanKind,
    refine::{
        body::{RStmt, RefinedBody},
        build::when::PredecessorBranch,
    },
};
use lang_frontend::parser::Expression;
use lang_frontend::type_checking::{BuiltinType, ParameterMode, UnitExpressionId};
use third::{ThirdPhysical, ThirdRetirement};

#[derive(Clone, Copy)]
pub(in crate::ssa::refine::build) struct Outer {
    entries: [BlockRef; 2],
    owners: [Slot; 3],
    third: Option<ThirdPhysical>,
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
        third: Option<ThirdRetirement>,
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

// Authenticate only the actual emitted one-field construction and ordinary
// literal output in the false arm. No spare operation may substitute a value
// from another source, add an effect, or keep a local owner/loan alive.
struct FalseLocalPhysical {
    bytes: [Vec<u8>; 2],
    // Constructor argument, constructor expression, binding marker, output
    // argument expression, output argument span, output call, temporary drop.
    spans: [Span; 7],
    types: [SsaTypeId; 3], // String, aggregate payload, resource
}

impl FalseLocalPhysical {
    fn matches(&self, body: &[RStmt], slots: &[EntityType], outer: [Slot; 3]) -> bool {
        let [
            lit,
            aggregate,
            allocation,
            alias,
            text,
            root,
            begin,
            print,
            end,
            temp_drop,
            local_drop,
        ] = body
        else {
            return false;
        };
        let [value, payload, owner, local, message, place, loan] =
            [lit, aggregate, allocation, alias, text, root, begin].map(|row| {
                match row.results.as_slice() {
                    [slot] => Some(*slot),
                    _ => None,
                }
            });
        let [
            Some(value),
            Some(payload),
            Some(owner),
            Some(local),
            Some(message),
            Some(place),
            Some(loan),
        ] = [value, payload, owner, local, message, place, loan]
        else {
            return false;
        };
        let defined = [value, payload, owner, local, message, place, loan];
        let [string, aggregate_ty, resource_ty] = self.types;
        let [
            constructor_arg,
            formation,
            marker,
            output_arg,
            output_place,
            output,
            temporary_origin,
        ] = self.spans;
        let [first_bytes, second_bytes] = &self.bytes;
        defined
            .iter()
            .enumerate()
            .all(|(index, slot)| !defined[..index].contains(slot) && !outer.contains(slot))
            && defined
                .into_iter()
                .zip([
                    EntityType::Value(string),
                    EntityType::Value(aggregate_ty),
                    EntityType::Value(resource_ty),
                    EntityType::Value(resource_ty),
                    EntityType::Value(string),
                    EntityType::Place(string),
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: string,
                    },
                ])
                .all(|(slot, ty)| slots.get(slot.0) == Some(&ty))
            && lit.span == constructor_arg
            && matches!(&lit.op, ROp::StringLiteral { string: ty, bytes } if *ty == string && bytes == first_bytes)
            && aggregate.span == formation
            && matches!(&aggregate.op, ROp::AggregateConstruct { aggregate: ty, fields } if *ty == aggregate_ty && fields == &[value])
            && allocation.span == formation
            && matches!(allocation.op, ROp::HeapAllocate { owner: ty, payload: actual } if ty == resource_ty && actual == payload)
            && matches!(alias.op, ROp::Alias { source } if source == owner)
            && text.span == output_arg
            && matches!(&text.op, ROp::StringLiteral { string: ty, bytes } if *ty == string && bytes == second_bytes)
            && root.span == output_place
            && matches!(root.op, ROp::RootPlace { owner } if owner == message)
            && begin.span == output_arg
            && matches!(begin.op, ROp::BorrowBegin { place: actual, kind: LoanKind::Shared } if actual == place)
            && print.span == output
            && matches!(print.op, ROp::PrintString { value } if value == loan)
            && end.span == output
            && matches!(end.op, ROp::BorrowEnd { loan: actual } if actual == loan)
            && temp_drop.span == temporary_origin
            && matches!(temp_drop.op, ROp::Drop { owner } if owner == message)
            && local_drop.span == marker
            && matches!(local_drop.op, ROp::Drop { owner } if owner == local)
            && [print, end, temp_drop, local_drop]
                .iter()
                .all(|row| row.results.is_empty())
    }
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
        let index = if control == guard.outer() && has_else == guard.false_arm().is_some() {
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
            let third = guard
                .third_sibling()
                .map(|column| {
                    ThirdPhysical::checked(self, proof, guard, column, entry, owners, span)
                })
                .transpose()?;
            self.guarded_partial_phase = Phase::Outer(Outer {
                entries,
                owners,
                third,
            });
        } else if let Phase::Outer(outer) = self.guarded_partial_phase {
            if index != 1
                || entry != outer.entries[0]
                || owners != outer.owners
                || outer
                    .third
                    .is_some_and(|column| self.bindings.get(&column.root) != Some(&column.owner()))
                || outer.third.is_some() != guard.third_sibling().is_some()
            {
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
            Phase::Inner { outer, entries }
                if control == proof.control
                    && [yes.block, no.block] == entries
                    && yes.dead.contains(&first)
                    && !yes.dead.contains(&second)
                    && !no.dead.contains(&first)
                    && no.dead.contains(&second)
                    && outer.third.is_none_or(|third| {
                        !yes.dead.contains(&third.root) && !no.dead.contains(&third.root)
                    }) =>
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
                    && !no.dead.contains(&second)
                    && outer.third.is_none_or(|third| {
                        !yes.dead.contains(&third.root) && no.dead.contains(&third.root)
                    }) =>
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
                if !self.body.blocks[yes.0].statements.is_empty() || carrier.slot == second {
                    return Err(invalid());
                }
                let body = &self.body.blocks[no.0].statements;
                if let Some(third) = outer.third {
                    if guard.false_local().is_some() || !third.matches_move(body) {
                        return Err(invalid());
                    }
                } else if let Some((symbol, formation, origin, output)) = guard.false_local() {
                    let arm = guard.false_arm().ok_or_else(invalid)?;
                    let (inner, _) = self.partial_resource_types(outer.owners[0], span)?;
                    // The ordinary Unit orchestrator shares this index.
                    // Query original ordinals even after emission consumed them;
                    // never scan the entire Unit cleanup table per candidate.
                    let drops = self.inputs.owned.drops();
                    let index = self.inputs.drop_index.ok_or_else(invalid)?;
                    let consumed_drop = |point, target, origin: Option<Span>| {
                        let mut found = None;
                        for &ordinal in index.emission_rows(point, drops) {
                            let row = drops.get(ordinal)?;
                            if row.point() != point {
                                return None;
                            }
                            if row.target() == target
                                && !row.is_conditional_temporary()
                                && origin.is_none_or(|at| row.value_origin() == at)
                                && found.replace((ordinal, row)).is_some()
                            {
                                return None;
                            }
                        }
                        let (ordinal, row) = found?;
                        self.consumed_drops
                            .contains(&ordinal)
                            .then_some(row.value_origin())
                    };
                    consumed_drop(
                        UnitDropPoint::AfterStatement(arm),
                        UnitDropTarget::Named(symbol),
                        Some(origin),
                    )
                    .ok_or_else(invalid)?;
                    let ctor = self
                        .inputs
                        .typed
                        .construction(formation)
                        .ok_or_else(invalid)?;
                    let [ctor_arg] = ctor.arguments() else {
                        return Err(invalid());
                    };
                    let ctor_arg = ctor_arg.argument();
                    let (Expression::Call { arguments, .. }, output_span) =
                        self.node(output.expression())?
                    else {
                        return Err(invalid());
                    };
                    let [print_arg] = arguments.as_slice() else {
                        return Err(invalid());
                    };
                    let arg = self.unit(print_arg.value);
                    if ctor_arg.source_unit() != self.inputs.source_unit
                        || arg.source_unit() != self.inputs.source_unit
                        || formation.source_unit() != self.inputs.source_unit
                        || output.source_unit() != self.inputs.source_unit
                    {
                        return Err(invalid());
                    }
                    let source_text = self
                        .inputs
                        .sources
                        .source_text(self.inputs.parsed.source_id())
                        .map_err(|_| invalid())?;
                    let bytes = |id: UnitExpressionId| {
                        string_literal::decode_plain(
                            self.inputs.parsed,
                            source_text,
                            id.expression(),
                        )?
                        .ok_or_else(invalid)
                    };
                    let string = self.ssa_type(
                        self.inputs
                            .typed
                            .types()
                            .builtin(BuiltinType::String)
                            .ok_or_else(invalid)?,
                        span,
                    )?;
                    let aggregate = self
                        .types
                        .heap_payloads
                        .get(&inner)
                        .copied()
                        .ok_or_else(invalid)?;
                    let temporary_origin = consumed_drop(
                        UnitDropPoint::CallReturn(output),
                        UnitDropTarget::Temporary(arg),
                        None,
                    )
                    .ok_or_else(invalid)?;
                    let expected = FalseLocalPhysical {
                        bytes: [bytes(ctor_arg)?, bytes(arg)?],
                        spans: [
                            self.span(ctor_arg.expression()),
                            self.span(formation.expression()),
                            origin,
                            self.span(print_arg.value),
                            print_arg.span,
                            output_span,
                            temporary_origin,
                        ],
                        types: [string, aggregate, inner],
                    };
                    if !expected.matches(body, &self.body.slots, outer.owners) {
                        return Err(invalid());
                    }
                } else if !body.is_empty() {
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
                let third = outer
                    .third
                    .map(|column| {
                        let nullable = checked[0].2.ok_or_else(invalid)?;
                        column.materialize(
                            &mut self.body,
                            self.types.ssa_types,
                            [yes, no],
                            join,
                            nullable,
                            span,
                        )
                    })
                    .transpose()?;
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
                    third,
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
            third,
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
            || !third::valid_retirement(
                outer.third,
                third,
                [first, last, ordinary],
                &self.body,
                join,
            )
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
                    outer.owners.contains(operand)
                        || [first, last].contains(operand)
                        || outer.third.is_some_and(|column| column.owner() == *operand)
                        || third.is_some_and(|row| row.slot() == *operand)
                })
            })
        {
            return Err(invalid());
        }
        if let Some(third) = third {
            self.push(
                ROp::Drop {
                    owner: third.slot(),
                },
                Vec::new(),
                span,
            )?;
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

#[cfg(test)]
mod false_local_tests {
    use super::*;
    use crate::ssa::model::Program;
    use lang_frontend::source::SourceMap;

    #[test]
    fn false_local_physical_chain_rejects_wrong_payload_loan_and_extra_output() {
        // Pure validator mutation test, not evidence of actual source lowering.
        let mut sources = SourceMap::new();
        let src = sources.add_source("proof.ko", "abcdefg").unwrap();
        let spans = std::array::from_fn(|i| sources.span(src, i, i + 1).unwrap());
        let [
            constructor,
            formation,
            marker,
            arg,
            argument_place,
            output,
            temporary,
        ] = spans;
        let mut program = Program::default();
        let module = program.add_module("proof");
        let module = program.module_mut(module).unwrap();
        let string = module.add_string_owner_type();
        let aggregate = module.add_aggregate_type("payload", vec![string]).unwrap();
        let resource = module.declare_heap_owner("Resource").unwrap();
        let expected = FalseLocalPhysical {
            bytes: [b"a".to_vec(), b"b".to_vec()],
            spans,
            types: [string, aggregate, resource],
        };
        let mut body = RefinedBody::default();
        let outer = std::array::from_fn(|_| body.slot(EntityType::Value(resource)));
        let value = body.slot(EntityType::Value(string));
        let payload = body.slot(EntityType::Value(aggregate));
        let owner = body.slot(EntityType::Value(resource));
        let local = body.slot(EntityType::Value(resource));
        let message = body.slot(EntityType::Value(string));
        let place = body.slot(EntityType::Place(string));
        let loan_ty = EntityType::Loan {
            kind: LoanKind::Shared,
            target: string,
        };
        let loan = body.slot(loan_ty);
        let wrong_loan = body.slot(loan_ty);
        let row = |op, result: Option<Slot>, span| RStmt {
            op,
            results: result.into_iter().collect(),
            span,
            loop_tag: None,
            fresh_loop_tag: None,
            loan_tag: None,
        };
        let physical = vec![
            row(
                ROp::StringLiteral {
                    string,
                    bytes: b"a".to_vec(),
                },
                Some(value),
                constructor,
            ),
            row(
                ROp::AggregateConstruct {
                    aggregate,
                    fields: vec![value],
                },
                Some(payload),
                formation,
            ),
            row(
                ROp::HeapAllocate {
                    owner: resource,
                    payload,
                },
                Some(owner),
                formation,
            ),
            row(ROp::Alias { source: owner }, Some(local), marker),
            row(
                ROp::StringLiteral {
                    string,
                    bytes: b"b".to_vec(),
                },
                Some(message),
                arg,
            ),
            row(
                ROp::RootPlace { owner: message },
                Some(place),
                argument_place,
            ),
            row(
                ROp::BorrowBegin {
                    place,
                    kind: LoanKind::Shared,
                },
                Some(loan),
                arg,
            ),
            row(ROp::PrintString { value: loan }, None, output),
            row(ROp::BorrowEnd { loan }, None, output),
            row(ROp::Drop { owner: message }, None, temporary),
            row(ROp::Drop { owner: local }, None, marker),
        ];
        assert!(expected.matches(&physical, &body.slots, outer));
        for (index, op) in [
            (
                1,
                ROp::AggregateConstruct {
                    aggregate,
                    fields: vec![message],
                },
            ),
            (
                4,
                ROp::StringLiteral {
                    string,
                    bytes: b"a".to_vec(),
                },
            ),
            (5, ROp::RootPlace { owner: value }),
            (7, ROp::PrintString { value: wrong_loan }),
            (8, ROp::BorrowEnd { loan: wrong_loan }),
            (10, ROp::Drop { owner: outer[0] }),
        ] {
            let mut changed = physical.clone();
            changed[index].op = op;
            assert!(
                !expected.matches(&changed, &body.slots, outer),
                "mutation {index}"
            );
        }
        let mut extra = physical.clone();
        extra.insert(8, physical[7].clone());
        assert!(!expected.matches(&extra, &body.slots, outer));
    }
}
