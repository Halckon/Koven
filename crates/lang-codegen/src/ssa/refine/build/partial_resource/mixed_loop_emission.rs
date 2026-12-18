//! Consume a checked mixed loop once on the taken edge and once on its sibling.
use super::super::LoopFrame;
use super::{Builder, LoopResourcePhase, mixed_loop_input::MixedLoopInput};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::LoanKind,
    refine::body::{BlockRef, ROp, RTerm, Slot},
};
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
    seen_cleanup: [bool; 2],
    retained_seen: bool,
}

enum Exit {
    Goto(BlockRef),
    Return,
}

impl<'proof> State<'proof> {
    pub(in crate::ssa::refine::build) fn new(plan: MixedLoopInput<'proof>) -> Self {
        Self {
            plan,
            guard: None,
            explicit: None,
            natural: None,
            pending: None,
            seen_cleanup: [false; 2],
            retained_seen: false,
        }
    }

    pub(in crate::ssa::refine::build) fn finish(&self, span: Span) -> Result<(), LoweringError> {
        if self.pending.is_some()
            || self.retained_seen != self.plan.retained.is_some()
            || self.explicit.is_none()
            || self.natural.is_none()
            || self.explicit == self.natural
            || self.seen_cleanup != [true; 2]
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
    pub(in crate::ssa::refine::build) fn begin_mixed_ordinary_cleanup(
        &self,
        point: UnitDropPoint,
        selected: &[(usize, UnitDropTarget, Span)],
    ) -> Result<Option<(usize, BlockRef, usize)>, LoweringError> {
        let Some(state) = self.mixed_loop_cleanup.as_ref() else {
            return Ok(None);
        };
        let row = if point == state.plan.carrier().cleanup {
            0
        } else if point == state.explicit_point() {
            1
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
        if state.seen_cleanup[row]
            || (row == 1 && state.guard != Some(block))
            || !state.plan.matches_ordinary(point, &observed)
        {
            return Err(invalid(self.inputs.span));
        }
        Ok(Some((
            row,
            block,
            self.body.blocks[block.0].statements.len(),
        )))
    }

    /// The authenticated ordinary actions must really emit, in order, on this edge.
    pub(in crate::ssa::refine::build) fn finish_mixed_ordinary_cleanup(
        &mut self,
        point: UnitDropPoint,
        (row, block, start): (usize, BlockRef, usize),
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
        state.seen_cleanup[row] = true;
        Ok(())
    }

    pub(in crate::ssa::refine::build) fn arm_mixed_loop_goto(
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
            || !state.seen_cleanup[1]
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
        self.push(ROp::Drop { owner: carrier }, Vec::new(), span)?;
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
        if !state.seen_cleanup[0]
            || state.explicit.is_none()
            || state.explicit == Some(block)
            || state.natural.is_some()
            || state.pending.is_some()
            || state.plan.carrier().cleanup != point
        {
            return Err(invalid(span));
        }
        self.finish_loop_resource_body(point)?;
        self.mixed_loop_cleanup
            .as_mut()
            .ok_or_else(|| invalid(span))?
            .natural = Some(block);
        Ok(())
    }
}
