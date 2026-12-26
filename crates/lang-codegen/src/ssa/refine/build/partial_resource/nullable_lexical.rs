//! SPEC-1408: two same-type affine nullable joins. No retained owner is wrapped.
use super::*;
use crate::ssa::refine::{
    body::{RStmt, RefinedBody},
    build::when::PredecessorBranch,
};
use lang_frontend::type_checking::UnitExpressionId;

#[derive(Clone, Copy)]
pub(in crate::ssa::refine::build) struct Outer {
    entries: [BlockRef; 2],
    owner: Slot,
    view: Slot,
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
        slot: Slot,
    },
    Final,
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

// Only actual linear continuing paths are allowed in this bounded slice. A
// direct call may split its entry/exit, but extra predecessors or branches do
// not inherit an affine ownership receipt by sharing a source span.
fn linear(body: &RefinedBody, start: BlockRef, end: BlockRef) -> Option<Vec<BlockRef>> {
    let mut path = Vec::new();
    let mut current = start;
    loop {
        if path.contains(&current) {
            return None;
        }
        path.push(current);
        let block = body.blocks.get(current.0)?;
        if current == end {
            return Some(path);
        }
        let (RTerm::Goto(next), _) = block.terminator.as_ref()? else {
            return None;
        };
        if incoming(body, *next) != [current] {
            return None;
        }
        current = *next;
    }
}

fn statements<'a>(body: &'a RefinedBody, path: &[BlockRef]) -> Vec<&'a RStmt> {
    path.iter()
        .flat_map(|block| body.blocks[block.0].statements.iter())
        .collect()
}

// Only the caller may choose these source slots after authenticating the
// physical take, both paths and the complete predecessor set.
fn materialize(
    body: &mut RefinedBody,
    nullable: SsaTypeId,
    exits: [BlockRef; 2],
    join: BlockRef,
    sources: [Option<Slot>; 2],
    span: Span,
) -> Result<Slot, LoweringError> {
    let invalid = || error(LoweringErrorKind::InvalidModel, span);
    if exits[0] == exits[1]
        || exits.contains(&join)
        || body.blocks.get(join.0).is_none()
        || sources[1].is_none()
        || sources[0] == sources[1]
        || sources
            .iter()
            .flatten()
            .any(|slot| body.slots.get(slot.0) != Some(&EntityType::Value(nullable)))
    {
        return Err(invalid());
    }
    let actual = incoming(body, join);
    if actual.len()!=2 || !exits.iter().all(|exit|actual.contains(exit))
        || !exits.iter().all(|exit|matches!(body.blocks.get(exit.0).and_then(|block|block.terminator.as_ref()),Some((RTerm::Goto(target),_)) if *target==join))
    { return Err(invalid()); }
    let slot = body.slot(EntityType::Value(nullable));
    for (exit, source) in exits.into_iter().zip(sources) {
        let op = source.map_or(ROp::NullableNull { nullable }, |source| ROp::Alias {
            source,
        });
        body.assign_partial_resource_edge(exit, op, slot, span);
    }
    Ok(slot)
}

fn exact_outer_edges(
    body: &RefinedBody,
    entry: BlockRef,
    owner: Slot,
    entries: [BlockRef; 2],
    source: Span,
) -> Option<Slot> {
    let (
        RTerm::NullBranch {
            owner: tested,
            when_null,
            when_non_null,
        },
        test_span,
    ) = body.blocks.get(entry.0)?.terminator.as_ref()?
    else {
        return None;
    };
    let view = body.blocks.get(when_non_null.0)?.view?;
    (*tested==owner && *test_span==source
        && std::collections::BTreeSet::from([entry,*when_null,*when_non_null,entries[0],entries[1]]).len()==5
        && incoming(body,*when_non_null)==[entry] && incoming(body,*when_null)==[entry]
        && matches!(body.blocks.get(when_non_null.0)?.terminator.as_ref(),Some((RTerm::Goto(target),_)) if *target==entries[0])
        && matches!(body.blocks.get(when_null.0)?.terminator.as_ref(),Some((RTerm::Goto(target),_)) if *target==entries[1])
        && incoming(body,entries[0])==[*when_non_null] && incoming(body,entries[1])==[*when_null]).then_some(view)
}

fn exact_consumed_path(
    body: &RefinedBody,
    ops: &[&RStmt],
    (owner, view): (Slot, Slot),
    resource: SsaTypeId,
    callee: FunctionId,
    [argument_span, call_span]: [Span; 2],
) -> bool {
    let [take, call] = ops else {
        return false;
    };
    let [result] = take.results.as_slice() else {
        return false;
    };
    take.span == argument_span
        && call.span == call_span
        && matches!(take.op,ROp::NullableTake{owner:actual,proof} if actual==owner && proof==view)
        && body.slots.get(result.0) == Some(&EntityType::Value(resource))
        && matches!(&call.op,ROp::DirectCall{callee:actual,receiver:None,arguments} if *actual==callee && arguments==&[*result])
        && call.results.is_empty()
}

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn split_nullable_lexical(
        &mut self,
        control: UnitExpressionId,
        condition: UnitExpressionId,
        entry: BlockRef,
        entries: [BlockRef; 2],
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(input) = self.inputs.nullable_lexical_resource else {
            return Ok(());
        };
        let proof = input.proof;
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let block = self.body.blocks.get(entry.0).ok_or_else(invalid)?;
        if control == proof.outer() {
            if !matches!(self.nullable_lexical_phase, Phase::Idle)
                || condition != proof.null_condition()
            {
                return Err(invalid());
            }
            let owner = *self.bindings.get(&proof.root()).ok_or_else(invalid)?;
            let view = exact_outer_edges(
                &self.body,
                entry,
                owner,
                entries,
                self.span(condition.expression()),
            )
            .ok_or_else(invalid)?;
            if self.body.slots.get(owner.0) != Some(&EntityType::Value(input.nullable))
                || self.body.slots.get(view.0)
                    != Some(&EntityType::Loan {
                        kind: crate::ssa::model::LoanKind::Shared,
                        target: input.resource,
                    })
                || !matches!(self.pending_views.as_slice(),[actual] if actual.symbol==proof.root() && actual.slot==view && actual.target==entries[0] && actual.borrowed_source.is_none() && actual.when_scope.is_none())
            {
                return Err(invalid());
            }
            self.nullable_lexical_phase = Phase::Outer(Outer {
                entries,
                owner,
                view,
            });
        } else if control == proof.inner() {
            let Phase::Outer(outer) = self.nullable_lexical_phase else {
                return Err(invalid());
            };
            if condition != proof.bool_condition()
                || linear(&self.body, outer.entries[0], entry).is_none()
            {
                return Err(invalid());
            }
            let &[_, flag] = self.inputs.parameters.as_slice() else {
                return Err(invalid());
            };
            let loan = *self.borrowed.get(&flag).ok_or_else(invalid)?;
            let Some((
                RTerm::Branch {
                    condition: actual,
                    when_true,
                    when_false,
                },
                _,
            )) = block.terminator.as_ref()
            else {
                return Err(invalid());
            };
            if [*when_true, *when_false] != entries
                || entries.contains(&entry)
                || entries[0] == entries[1]
                || !matches!(self.active_views.as_slice(),[view] if view.symbol==proof.root() && view.slot==outer.view)
                || !block.statements.iter().any(|stmt| {
                    stmt.span == self.span(condition.expression())
                        && stmt.results == [*actual]
                        && matches!(stmt.op,ROp::ReadLoan{loan:read} if read==loan)
                })
                || incoming(&self.body, entries[0]) != [entry]
                || incoming(&self.body, entries[1]) != [entry]
            {
                return Err(invalid());
            }
            self.nullable_lexical_phase = Phase::Inner { outer, entries };
        } else {
            return Err(invalid());
        }
        Ok(())
    }

    // Capture separate actual ownership/view states BEFORE join_views replaces
    // them with the intersection/union used for ordinary continuation.
    pub(in crate::ssa::refine::build) fn check_nullable_lexical_predecessors(
        &self,
        control: UnitExpressionId,
        predecessors: &[PredecessorBranch],
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(input) = self.inputs.nullable_lexical_resource else {
            return Ok(());
        };
        let proof = input.proof;
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let [yes, no] = predecessors else {
            return Err(invalid());
        };
        if yes.block == no.block
            || !yes.dead.contains(&proof.root())
            || no.dead.contains(&proof.root())
            || !yes.views.is_empty()
        {
            return Err(invalid());
        }
        match self.nullable_lexical_phase {
            Phase::Inner { outer, entries }
                if control == proof.inner()
                    && matches!(no.views.as_slice(),[view] if view.slot==outer.view && view.symbol==proof.root())
                    && linear(&self.body, entries[0], yes.block).is_some()
                    && linear(&self.body, entries[1], no.block).is_some() =>
            {
                Ok(())
            }
            Phase::Intermediate { outer, join, .. }
                if control == proof.outer()
                    && no.views.is_empty()
                    && linear(&self.body, join, yes.block).is_some()
                    && linear(&self.body, outer.entries[1], no.block).is_some() =>
            {
                Ok(())
            }
            _ => Err(invalid()),
        }
    }

    pub(in crate::ssa::refine::build) fn join_nullable_lexical(
        &mut self,
        control: UnitExpressionId,
        entries: [BlockRef; 2],
        exits: &[BlockRef],
        join: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(input) = self.inputs.nullable_lexical_resource else {
            return Ok(());
        };
        let proof = input.proof;
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let [yes, no] = exits else {
            return Err(invalid());
        };
        if self.current(span)? != join
            || !self.active_views.is_empty()
            || self.partial_resource_carrier.is_some()
            || self.partial_resource_consumed
        {
            return Err(invalid());
        }
        match self.nullable_lexical_phase {
            Phase::Inner {
                outer,
                entries: actual,
            } if control == proof.inner() && entries == actual => {
                let consumed = linear(&self.body, entries[0], *yes).ok_or_else(invalid)?;
                let retained = linear(&self.body, entries[1], *no).ok_or_else(invalid)?;
                if consumed.iter().any(|block| retained.contains(block)) {
                    return Err(invalid());
                }
                if !exact_consumed_path(
                    &self.body,
                    &statements(&self.body, &consumed),
                    (outer.owner, outer.view),
                    input.resource,
                    input.callee,
                    [
                        self.span(proof.argument().expression()),
                        self.span(proof.call().expression()),
                    ],
                ) || !matches!(statements(&self.body,&retained).as_slice(),[stmt] if matches!(stmt.op,ROp::BorrowEnd{loan} if loan==outer.view))
                {
                    return Err(invalid());
                }
                let slot = materialize(
                    &mut self.body,
                    input.nullable,
                    [*yes, *no],
                    join,
                    [None, Some(outer.owner)],
                    span,
                )?;
                self.nullable_lexical_phase = Phase::Intermediate { outer, join, slot };
            }
            Phase::Intermediate {
                outer,
                join: inner_join,
                slot,
            } if control == proof.outer() && entries == outer.entries => {
                let continuing = linear(&self.body, inner_join, *yes).ok_or_else(invalid)?;
                let null = linear(&self.body, entries[1], *no).ok_or_else(invalid)?;
                if continuing.iter().any(|block| null.contains(block))
                    || !statements(&self.body, &null).is_empty()
                {
                    return Err(invalid());
                }
                let ops = statements(&self.body, &continuing);
                // Literal output's own short loan/drop remains ordinary. It
                // must not touch either carrier or old nullable source/view.
                if ops.iter().any(|stmt| {
                    stmt.op
                        .operands()
                        .iter()
                        .any(|operand| [outer.owner, outer.view, slot].contains(operand))
                }) || ops
                    .iter()
                    .filter(|stmt| {
                        matches!(stmt.op, ROp::PrintString { .. })
                            && stmt.span == self.span(proof.output().expression())
                    })
                    .count()
                    != 1
                {
                    return Err(invalid());
                }
                let carrier = materialize(
                    &mut self.body,
                    input.nullable,
                    [*yes, *no],
                    join,
                    [Some(slot), Some(outer.owner)],
                    span,
                )?;
                self.partial_resource_carrier = Some(PartialResourceCarrier {
                    slot: carrier,
                    first_drop: None,
                    point: proof.exit(),
                    ordinary: None,
                });
                self.nullable_lexical_phase = Phase::Final;
            }
            _ => return Err(invalid()),
        }
        Ok(())
    }

    pub(in crate::ssa::refine::build) fn finish_nullable_lexical_at(
        &mut self,
        point: UnitDropPoint,
    ) -> Result<bool, LoweringError> {
        let Some(input) = self.inputs.nullable_lexical_resource else {
            return Ok(false);
        };
        let proof = input.proof;
        if point != proof.exit() {
            return Ok(false);
        }
        if !matches!(self.nullable_lexical_phase, Phase::Final)
            || !self.active_views.is_empty()
            || self.partial_resource_consumed
            || !self.maybe_finish_partial_resource(point, proof.original())?
        {
            return Err(error(LoweringErrorKind::InvalidModel, proof.original()));
        }
        self.nullable_lexical_phase = Phase::Closed;
        Ok(true)
    }

    pub(in crate::ssa::refine::build) fn nullable_lexical_complete(&self) -> bool {
        matches!(
            (
                self.inputs.nullable_lexical_resource.is_some(),
                self.nullable_lexical_phase
            ),
            (true, Phase::Closed) | (false, Phase::Idle)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssa::model::{LoanKind, Program};
    use lang_frontend::source::SourceMap;

    #[test]
    fn nullable_lexical_joins_reject_extra_edges_wrong_polarity_and_wrong_owner_without_mutation() {
        let mut sources = SourceMap::new();
        let source = sources.add_source("c1.ko", "guard take call").unwrap();
        let guard = sources.span(source, 0, 5).unwrap();
        let argument = sources.span(source, 6, 10).unwrap();
        let call = sources.span(source, 11, 15).unwrap();
        let mut program = Program::default();
        let id = program.add_module("c1");
        let module = program.module_mut(id).unwrap();
        let inner = module.declare_heap_owner("R").unwrap();
        let nullable = module.add_nullable_handle_type(inner).unwrap();
        let mut body = RefinedBody::default();
        let owner = body.slot(EntityType::Value(nullable));
        let wrong = body.slot(EntityType::Value(nullable));
        let taken = body.slot(EntityType::Value(inner));
        let unrelated = body.slot(EntityType::Value(inner));
        let view = body.slot(EntityType::Loan {
            kind: LoanKind::Shared,
            target: inner,
        });
        let wrong_view = body.slot(EntityType::Loan {
            kind: LoanKind::Shared,
            target: inner,
        });
        let [split, present, null, yes, no, join, extra] = std::array::from_fn(|_| body.block());
        body.blocks[split.0].terminator = Some((
            RTerm::NullBranch {
                owner,
                when_null: null,
                when_non_null: present,
            },
            guard,
        ));
        body.blocks[present.0].view = Some(view);
        body.blocks[present.0].terminator = Some((RTerm::Goto(yes), guard));
        body.blocks[null.0].terminator = Some((RTerm::Goto(no), guard));
        assert_eq!(
            exact_outer_edges(&body, split, owner, [yes, no], guard),
            Some(view)
        );
        assert_eq!(
            exact_outer_edges(&body, split, wrong, [yes, no], guard),
            None
        );
        assert_eq!(
            exact_outer_edges(&body, split, owner, [no, yes], guard),
            None
        );
        body.blocks[extra.0].terminator = Some((RTerm::Goto(yes), guard));
        assert_eq!(
            exact_outer_edges(&body, split, owner, [yes, no], guard),
            None
        );
        body.blocks[extra.0].terminator = None;
        let callee = FunctionId {
            module: id,
            index: 1,
        };
        let direct = |argument_slot| RStmt {
            loop_tag: None,
            fresh_loop_tag: None,
            loan_tag: None,
            op: ROp::DirectCall {
                callee,
                receiver: None,
                arguments: vec![argument_slot],
            },
            results: Vec::new(),
            span: call,
        };
        let take = |owner, proof| RStmt {
            loop_tag: None,
            fresh_loop_tag: None,
            loan_tag: None,
            op: ROp::NullableTake { owner, proof },
            results: vec![taken],
            span: argument,
        };
        let valid_take = take(owner, view);
        let valid_call = direct(taken);
        let proof = |ops: &[&RStmt]| {
            exact_consumed_path(&body, ops, (owner, view), inner, callee, [argument, call])
        };
        assert!(proof(&[&valid_take, &valid_call]));
        assert!(!proof(&[&take(wrong, view), &valid_call]));
        assert!(!proof(&[&take(owner, wrong_view), &valid_call]));
        assert!(!proof(&[&valid_take, &direct(unrelated)]));
        assert!(!proof(&[&valid_call, &valid_take]));
        assert!(!proof(&[&valid_take]));
        body.blocks[yes.0].terminator = Some((RTerm::Goto(join), guard));
        body.blocks[no.0].terminator = Some((RTerm::Goto(join), guard));
        body.blocks[extra.0].terminator = Some((RTerm::Goto(join), guard));
        let slots = body.slots.len();
        assert!(
            materialize(
                &mut body,
                nullable,
                [yes, no],
                join,
                [None, Some(owner)],
                guard
            )
            .is_err()
        );
        body.blocks[extra.0].terminator = None;
        assert!(
            materialize(
                &mut body,
                nullable,
                [yes, no],
                join,
                [None, Some(taken)],
                guard
            )
            .is_err()
        );
        assert!(
            materialize(
                &mut body,
                nullable,
                [yes, no],
                join,
                [Some(owner), Some(owner)],
                guard
            )
            .is_err()
        );
        assert_eq!(body.slots.len(), slots);
        assert!(body.blocks.iter().all(|b| b.statements.is_empty()));
        let carrier = materialize(
            &mut body,
            nullable,
            [yes, no],
            join,
            [None, Some(owner)],
            guard,
        )
        .unwrap();
        assert!(
            matches!(body.blocks[yes.0].statements.as_slice(),[stmt] if stmt.results==[carrier] && matches!(stmt.op,ROp::NullableNull{nullable:ty} if ty==nullable))
        );
        assert!(
            matches!(body.blocks[no.0].statements.as_slice(),[stmt] if stmt.results==[carrier] && matches!(stmt.op,ROp::Alias{source} if source==owner))
        );
    }
}
