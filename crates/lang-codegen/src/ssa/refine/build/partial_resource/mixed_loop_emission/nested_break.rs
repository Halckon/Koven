//! Actual Refine blocks for the exact authenticated inner lexical exit.
use super::*;
use crate::ssa::model::{ComparisonOperator, ScalarConstant};
use lang_frontend::type_checking::UnitStatementId;

pub(super) struct Region {
    preheader: BlockRef,
    header: BlockRef,
    body: BlockRef,
    false_edge: BlockRef,
    pub(super) exit: BlockRef,
    first_extra: usize,
    outer_header: BlockRef,
    original: Slot,
    carrier: Slot,
    counter: Slot,
    jump_seen: bool,
    pub(super) finished: bool,
}

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn begin_mixed_nested_break(
        &mut self,
        statement: UnitStatementId,
        condition: UnitExpressionId,
        body: UnitStatementId,
        [header, body_block, false_edge, exit]: [BlockRef; 4],
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(state) = self.mixed_loop_cleanup.as_ref() else {
            return Ok(());
        };
        let Some(site) = state
            .plan
            .nested_break
            .filter(|site| site.statement == statement)
        else {
            return Ok(());
        };
        let LoopResourcePhase::Joined {
            header: outer_header,
            original,
            carrier,
        } = self.loop_resource
        else {
            return Err(invalid(span));
        };
        let preheader = self.current(span)?;
        let counter = *self
            .bindings
            .get(&site.counter)
            .ok_or_else(|| invalid(span))?;
        let blocks = [header, body_block, false_edge, exit];
        if state.nested_region.is_some()
            || state.guard.is_some()
            || site.condition != condition
            || site.body != body
            || self.loops.last().is_none_or(|frame| {
                frame.statement != state.plan.carrier().statement
                    || frame.continue_target != outer_header
            })
            || self.loops.len() != 1
            || blocks
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != 4
            || blocks.iter().any(|block| {
                *block == preheader
                    || *block == outer_header
                    || self.body.blocks.get(block.0).is_none_or(|row| {
                        row.has_predecessor
                            || !row.statements.is_empty()
                            || row.terminator.is_some()
                    })
            })
            || self.bindings.get(&state.plan.carrier().edge.root) != Some(&original)
            || [original, carrier].contains(&counter)
        {
            return Err(invalid(span));
        }
        let region = Region {
            preheader,
            header,
            body: body_block,
            false_edge,
            exit,
            first_extra: self.body.blocks.len(),
            outer_header,
            original,
            carrier,
            counter,
            jump_seen: false,
            finished: false,
        };
        self.mixed_loop_cleanup
            .as_mut()
            .ok_or_else(|| invalid(span))?
            .nested_region = Some(region);
        Ok(())
    }

    pub(super) fn check_mixed_nested_jump(
        &mut self,
        jump: UnitExpressionId,
        frame: LoopFrame,
        is_break: bool,
        target: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(state) = self.mixed_loop_cleanup.as_ref() else {
            return Ok(());
        };
        let Some(site) = state.plan.nested_break else {
            return Ok(());
        };
        if frame.statement != site.statement && jump != site.jump {
            return Ok(());
        }
        let region = state.nested_region.as_ref().ok_or_else(|| invalid(span))?;
        if region.jump_seen
            || region.finished
            || !is_break
            || jump != site.jump
            || span != site.jump_span
            || frame.statement != site.statement
            || frame.exit != region.exit
            || frame.continue_target != region.header
            || target != region.exit
            || self.current(span)? != region.body
            || !matches!(self.loop_resource,LoopResourcePhase::Joined{header,original,carrier} if (header,original,carrier)==(region.outer_header,region.original,region.carrier))
        {
            return Err(invalid(span));
        }
        self.mixed_loop_cleanup
            .as_mut()
            .and_then(|state| state.nested_region.as_mut())
            .ok_or_else(|| invalid(span))?
            .jump_seen = true;
        Ok(())
    }

    pub(in crate::ssa::refine::build) fn finish_mixed_nested_break(
        &mut self,
        statement: UnitStatementId,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(state) = self.mixed_loop_cleanup.as_ref() else {
            return Ok(());
        };
        let Some(site) = state
            .plan
            .nested_break
            .filter(|site| site.statement == statement)
        else {
            return Ok(());
        };
        let region = state.nested_region.as_ref().ok_or_else(|| invalid(span))?;
        if region.finished
            || !region.jump_seen
            || self.body.blocks.len() != region.first_extra
            || !matches!(self.loop_resource,LoopResourcePhase::Joined{header,original,carrier} if (header,original,carrier)==(region.outer_header,region.original,region.carrier))
            || self.bindings.get(&state.plan.carrier().edge.root) != Some(&region.original)
            || self.bindings.get(&site.counter) != Some(&region.counter)
            || self
                .loops
                .last()
                .is_none_or(|frame| frame.statement != state.plan.carrier().statement)
        {
            return Err(invalid(span));
        }
        let blocks = &self.body.blocks;
        let goto = |from: BlockRef, to: BlockRef| matches!(blocks[from.0].terminator.as_ref(),Some((RTerm::Goto(actual),_)) if *actual==to);
        if !goto(region.preheader, region.header)
            || !goto(region.body, region.exit)
            || !goto(region.false_edge, region.exit)
            || !matches!(blocks[region.body.0].terminator.as_ref(),Some((RTerm::Goto(target),origin)) if *target==region.exit&&*origin==site.jump_span)
            || !blocks[region.exit.0].has_predecessor
            || !blocks[region.exit.0].statements.is_empty()
            || blocks[region.exit.0].terminator.is_some()
        {
            return Err(invalid(span));
        }
        let Some((
            RTerm::Branch {
                condition,
                when_true,
                when_false,
            },
            _,
        )) = blocks[region.header.0].terminator.as_ref()
        else {
            return Err(invalid(span));
        };
        if [*when_true, *when_false] != [region.body, region.false_edge] {
            return Err(invalid(span));
        }
        let mut compares = blocks[region.header.0]
            .statements
            .iter()
            .filter(|row| row.span == site.condition_span && matches!(row.op, ROp::Compare { .. }));
        let compare = compares.next().ok_or_else(|| invalid(span))?;
        let ROp::Compare {
            operator: ComparisonOperator::LessThan,
            left,
            right,
        } = compare.op
        else {
            return Err(invalid(span));
        };
        if compares.next().is_some()
            || compare.results.as_slice() != [*condition]
            || left != region.counter
        {
            return Err(invalid(span));
        }
        let mut constants = blocks[region.header.0]
            .statements
            .iter()
            .filter(|row| row.span == site.bound_span);
        if !constants.next().is_some_and(|row| {
            matches!(row.op,ROp::Constant(ScalarConstant::Integer(value)) if value==site.bound)
                && row.results.as_slice() == [right]
        }) || constants.next().is_some()
        {
            return Err(invalid(span));
        }
        // Exactly one real static output in the taken inner body. No calls,
        // owner operations or loop transfer may touch the outer carrier.
        let body_rows = &blocks[region.body.0].statements;
        let source_text = self
            .inputs
            .sources
            .source_text(self.inputs.parsed.source_id())
            .map_err(|_| invalid(span))?;
        let expected = crate::ssa::lowering_support::string_literal::decode_plain(
            self.inputs.parsed,
            source_text,
            site.output_arg.expression(),
        )?
        .ok_or_else(|| invalid(span))?;
        let [literal, place, borrow, print, end, drop] = body_rows.as_slice() else {
            return Err(invalid(span));
        };
        let [owner] = literal.results.as_slice() else {
            return Err(invalid(span));
        };
        let [root_place] = place.results.as_slice() else {
            return Err(invalid(span));
        };
        let [loan] = borrow.results.as_slice() else {
            return Err(invalid(span));
        };
        if !matches!(&literal.op,ROp::StringLiteral{bytes,..} if *bytes==expected)
            || !matches!(place.op,ROp::RootPlace{owner:actual} if actual==*owner)
            || !matches!(borrow.op,ROp::BorrowBegin{place,kind:LoanKind::Shared} if place==*root_place)
            || !matches!(print.op,ROp::PrintString{value} if value==*loan)
            || print.span != site.output_span
            || !print.results.is_empty()
            || !matches!(end.op,ROp::BorrowEnd{loan:actual} if actual==*loan)
            || !end.results.is_empty()
            || !matches!(drop.op,ROp::Drop{owner:actual} if actual==*owner)
            || !drop.results.is_empty()
        {
            return Err(invalid(span));
        }
        if !blocks[region.false_edge.0].statements.is_empty() {
            return Err(invalid(span));
        }
        let forbidden = [region.original, region.carrier];
        for block in [region.header, region.body, region.false_edge, region.exit] {
            let row = &blocks[block.0];
            if row.statements.iter().any(|stmt| {
                stmt.op
                    .operands()
                    .iter()
                    .chain(&stmt.results)
                    .any(|slot| forbidden.contains(slot))
            }) || row.pinned.iter().any(|slot| forbidden.contains(slot))
                || row.view.is_some_and(|slot| forbidden.contains(&slot))
                || row.terminator.as_ref().is_some_and(|(term, _)| {
                    term.operands().iter().any(|slot| forbidden.contains(slot))
                })
            {
                return Err(invalid(span));
            }
        }
        // No additional predecessor is allowed to enter the nested region or
        // to target its exit. The guard consumes this same exit afterwards.
        for (index, row) in blocks.iter().enumerate() {
            let source = BlockRef(index);
            if let Some((term, _)) = &row.terminator {
                for target in term.successors() {
                    if [region.header, region.body, region.false_edge, region.exit]
                        .contains(&target)
                        && !matches!((source,target),(s,t) if (s==region.preheader&&t==region.header)
                            ||(s==region.header&&[region.body,region.false_edge].contains(&t))
                            ||([region.body,region.false_edge].contains(&s)&&t==region.exit))
                    {
                        return Err(invalid(span));
                    }
                }
            }
        }
        self.mixed_loop_cleanup
            .as_mut()
            .and_then(|state| state.nested_region.as_mut())
            .ok_or_else(|| invalid(span))?
            .finished = true;
        Ok(())
    }
}
