//! Finite nested owner carrier: peel the thin entry and keep only owning f in steady state.
use super::*;
use lang_frontend::ownership_checking::UnitLoanTarget;
mod prior_thin;
mod selected_list;
pub(in crate::ssa::refine) use prior_thin::checked as prior_thin_site;
pub(in crate::ssa) enum OwnedNestedSite {
    SelectedList(Box<selected_list::SelectedListSite>),
    PriorThin(Box<prior_thin::PriorThinSite>),
}
impl OwnedNestedSite {
    fn matches(&self, provider: UnitStatementId, body: StatementId) -> bool {
        match self {
            Self::SelectedList(site) => site.provider == provider && site.body == body,
            Self::PriorThin(site) => site.provider == provider && site.body == body,
        }
    }
}
pub(in crate::ssa::refine) use selected_list::checked_first_body;
mod site;
pub(in crate::ssa::refine) use site::accepts;
#[cfg(test)]
mod tests;

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn lower_owned_nested_loop(
        &mut self,
        provider: UnitStatementId,
        source: Slot,
        body: StatementId,
        span: Span,
    ) -> Result<bool, LoweringError> {
        if self
            .selected_list
            .as_ref()
            .is_some_and(|proof| proof.matches(provider, body))
        {
            let proof = self
                .selected_list
                .take()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            match proof {
                OwnedNestedSite::SelectedList(proof) => {
                    self.lower_selected_list_complete(*proof, span)?
                }
                OwnedNestedSite::PriorThin(proof) => self.lower_prior_thin_carrier(*proof, span)?,
            }
            return Ok(true);
        }
        let Some(site) = site::checked(self.inputs)
            .filter(|site| site.provider == provider && site.body == body)
        else {
            return Ok(false);
        };
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let inputs = self.inputs;
        let site::Site {
            scope,
            terminal,
            assignment,
            symbol,
            first,
            terminal_row,
            names,
            physical,
            initial,
            marker,
            body_exit,
            ..
        } = site;
        let frame = *self.loops.last().ok_or_else(missing)?;
        let seq = frame.seq_for.ok_or_else(missing)?;
        let plan = self
            .inputs
            .ordinary_iteration(provider)
            .ok_or_else(missing)?;
        let Some(UnitLoanTarget::Place(place)) = plan.source() else {
            return Err(missing());
        };
        let pd = plan.descriptor();
        if frame.statement != provider
            || seq.source_loan != source
            || !place.is_root()
            || inputs.parameters.as_slice() != [place.root()]
            || pd.provider() != IterationProvider::Sequential(SequentialContainerKind::List)
            || pd.binding()
                != &lang_frontend::type_checking::UnitSequentialIterationBinding::Discard
        {
            return Err(missing());
        }

        let thin = *self.bindings.get(&symbol).ok_or_else(missing)?;
        let EntityType::Value(thin_type) = self.body.slots[thin.0] else {
            return Err(missing());
        };
        if thin_type != initial
            || !matches!(
                self.types.ssa_types.get(thin_type.index()),
                Some(crate::ssa::model::SsaTypeKind::FunctionPointer { .. })
            )
            || thin_type == physical.0
        {
            return Err(missing());
        }
        let current = self.block.ok_or_else(missing)?;
        let (length, zero) = self
            .body
            .blocks
            .iter()
            .find_map(|b| {
                let (
                    RTerm::Branch {
                        condition,
                        when_true,
                        when_false,
                    },
                    _,
                ) = b.terminator.as_ref()?
                else {
                    return None;
                };
                let compare = b.statements.iter().find(|i| i.results == [*condition])?;
                match compare.op {
                    ROp::Compare {
                        operator: ComparisonOperator::LessThan,
                        left,
                        right,
                    } if *when_true == current && when_true != when_false && left == seq.cursor => {
                        Some((right, *when_false))
                    }
                    _ => None,
                }
            })
            .ok_or_else(missing)?;
        if !self
            .body
            .blocks
            .iter()
            .flat_map(|b| &b.statements)
            .any(|stmt| {
                stmt.results == [length]
                    && matches!(stmt.op, ROp::ContainerLength { owner } if owner == source)
            })
        {
            return Err(missing());
        }
        let continuing = matches!(body_exit, UnitIterationExitKind::Continue(_));
        let breaking = matches!(body_exit, UnitIterationExitKind::Break(_));
        let jump_target = if continuing || breaking {
            let target = self.body.block();
            let frame = self.loops.last_mut().ok_or_else(missing)?;
            if breaking {
                frame.exit = target;
            } else {
                frame.continue_target = target;
            }
            Some(target)
        } else {
            None
        };
        let from_body = if continuing || breaking {
            Lowered::Diverged
        } else {
            Lowered::Unit
        };
        let live_block = |expected| {
            if continuing || breaking {
                None
            } else {
                Some(expected)
            }
        };
        self.nested_borrowed_rebind.first = Some((assignment, symbol, thin_type, physical.0));
        let first_emit = self.statement(body);
        self.nested_borrowed_rebind.first = None;
        if first_emit? != from_body
            || self.block != live_block(current)
            || !self.consumed_drops.contains(&first.row)
        {
            return Err(missing());
        }
        let fresh = *self.bindings.get(&symbol).ok_or_else(missing)?;
        self.verify_owned_construction(current, thin, fresh, physical, names, marker, span)?;

        if breaking {
            let taken = jump_target.ok_or_else(missing)?;
            let ops = &self.body.blocks[current.0];
            let [element, provider_end] = ops
                .statements
                .iter()
                .filter_map(|op| match op.op {
                    ROp::BorrowEnd { loan } if loan == seq.elem_loan || loan == source => {
                        Some(loan)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
                .try_into()
                .map_err(|_| missing())?;
            if element != seq.elem_loan
                || provider_end != source
                || !matches!(ops.terminator.as_ref(), Some((RTerm::Goto(target), _)) if *target == taken)
            {
                return Err(missing());
            }
            let join = self.body.block();
            self.finish_owned_carrier_exhaustion(
                join,
                provider,
                source,
                [(zero, thin), (taken, fresh)],
                symbol,
                terminal,
                terminal_row,
                None,
                true,
                span,
            )?;
            self.nested_borrowed_rebind.terminal = Some((
                UnitStatementId::new(inputs.source_unit, scope),
                UnitStatementId::new(inputs.source_unit, terminal),
            ));
            let mark = self.enter(join);
            self.leave_unclaimed(mark, span)?;
            return Ok(true);
        }
        let steady = jump_target.unwrap_or_else(|| self.body.block());
        let repeat = self.body.block();
        let full = self.body.block();
        let join = self.body.block();
        let verify_jump = |builder: &Self,
                           block: crate::ssa::refine::body::BlockRef,
                           element: Slot| {
            let block = &builder.body.blocks[block.0];
            matches!(block.terminator.as_ref(), Some((RTerm::Goto(target), _)) if *target == steady)
                && block
                    .statements
                    .iter()
                    .filter(|op| matches!(op.op, ROp::BorrowEnd { loan } if loan == element))
                    .count()
                    == 1
                && !block
                    .statements
                    .iter()
                    .any(|op| matches!(op.op, ROp::BorrowEnd { loan } if loan == source))
        };
        if continuing && !verify_jump(self, current, seq.elem_loan) {
            return Err(missing());
        }
        if continuing {
            self.enter_linked_owned_carrier_steady(
                seq,
                length,
                [steady, repeat, full],
                &[fresh, source],
                span,
            )?;
        } else {
            self.enter_owned_carrier_steady(
                seq,
                length,
                [steady, repeat, full],
                &[fresh, source],
                span,
            )?;
        }
        let element = self.value(
            ROp::ContainerElementPlace {
                owner: source,
                index: seq.cursor,
            },
            EntityType::Place(inner_provider_elem_type(self, seq.elem_loan, span)?),
            span,
        )?;
        let loan = self.value(
            ROp::BorrowBegin {
                place: element,
                kind: LoanKind::Shared,
            },
            self.body.slots[seq.elem_loan.0],
            span,
        )?;
        self.loops
            .last_mut()
            .ok_or_else(missing)?
            .seq_for
            .as_mut()
            .ok_or_else(missing)?
            .elem_loan = loan;
        self.nested_borrowed_rebind.continuation = Some((first, fresh));
        if self.statement(body)? != from_body
            || self.block != live_block(repeat)
            || self.nested_borrowed_rebind.continuation.is_some()
        {
            return Err(missing());
        }
        self.verify_owned_construction(repeat, fresh, fresh, physical, names, marker, span)?;
        if continuing && !verify_jump(self, repeat, loan) {
            return Err(missing());
        }
        if !continuing {
            self.advance_sequential_cursor(seq, span)?;
            self.goto(steady, span)?;
        }

        self.finish_owned_carrier_exhaustion(
            join,
            provider,
            source,
            [(zero, thin), (full, fresh)],
            symbol,
            terminal,
            terminal_row,
            None,
            false,
            span,
        )?;
        self.nested_borrowed_rebind.terminal = Some((
            UnitStatementId::new(inputs.source_unit, scope),
            UnitStatementId::new(inputs.source_unit, terminal),
        ));
        let mark = self.enter(join);
        self.leave_unclaimed(mark, span)?;
        Ok(true)
    }

    /// Enter the real positive steady edge while retaining one typed provider
    /// and the caller's exact physical carrier slots. The caller still owns
    /// element creation and all source-specific retirement rows.
    fn enter_owned_carrier_steady(
        &mut self,
        seq: SeqForFrame,
        length: Slot,
        blocks: [crate::ssa::refine::body::BlockRef; 3],
        carried: &[Slot],
        span: Span,
    ) -> Result<(), LoweringError> {
        self.advance_sequential_cursor(seq, span)?;
        self.goto(blocks[0], span)?;
        self.enter_linked_owned_carrier_steady(seq, length, blocks, carried, span)
    }

    fn enter_linked_owned_carrier_steady(
        &mut self,
        seq: SeqForFrame,
        length: Slot,
        [steady, repeat, exhausted]: [crate::ssa::refine::body::BlockRef; 3],
        carried: &[Slot],
        span: Span,
    ) -> Result<(), LoweringError> {
        for block in [steady, repeat, exhausted] {
            self.body.blocks[block.0]
                .pinned
                .extend(carried.iter().copied());
        }
        self.body.blocks[steady.0].preserve_header = true;
        let mark = self.enter(steady);
        self.leave_unclaimed(mark, span)?;
        let boolean = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::Boolean)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let condition = self.value(
            ROp::Compare {
                operator: ComparisonOperator::LessThan,
                left: seq.cursor,
                right: length,
            },
            EntityType::Value(self.ssa_type(boolean, span)?),
            span,
        )?;
        self.terminate(
            RTerm::Branch {
                condition,
                when_true: repeat,
                when_false: exhausted,
            },
            span,
        )?;
        let mark = self.enter(repeat);
        self.leave_unclaimed(mark, span)
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_owned_carrier_exhaustion(
        &mut self,
        join: crate::ssa::refine::body::BlockRef,
        provider: UnitStatementId,
        source: Slot,
        roles: [(crate::ssa::refine::body::BlockRef, Slot); 2],
        symbol: UnitSymbolId,
        terminal: StatementId,
        terminal_row: Retirement,
        direct_exit_owner: Option<Retirement>,
        taken_provider_ended: bool,
        span: Span,
    ) -> Result<(), LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let frame = self.loops.pop().ok_or_else(missing)?;
        for (index, (block, owner)) in roles.into_iter().enumerate() {
            if index == 1 {
                self.nested_borrowed_rebind.continuation = Some((terminal_row, owner));
            }
            self.bindings.insert(symbol, owner);
            let already_ended = index == 1 && taken_provider_ended;
            if !already_ended {
                self.loops.push(frame);
            }
            let mark = self.enter(block);
            self.leave_unclaimed(mark, span)?;
            let begin = self.body.blocks[block.0].statements.len();
            let auxiliary = direct_exit_owner
                .map(|row| {
                    if row.point != UnitDropPoint::LoopExit(provider) || row.symbol == symbol {
                        return Err(missing());
                    }
                    self.bindings
                        .get(&row.symbol)
                        .copied()
                        .filter(|slot| *slot != owner)
                        .ok_or_else(missing)
                })
                .transpose()?;
            if !already_ended {
                self.drops(UnitDropPoint::LoopExit(provider))?;
            }
            if direct_exit_owner.is_some_and(|row| {
                !self.consumed_drops.contains(&row.row) || !self.dead.contains(&row.symbol)
            }) {
                return Err(missing());
            }
            if !already_ended {
                self.loops.pop();
            }
            if self.statement(terminal)? != Lowered::Unit
                || self.block != Some(block)
                || self.nested_borrowed_rebind.continuation.is_some()
            {
                return Err(missing());
            }
            let operations = self.before_terminal_unit_binding(
                terminal,
                &self.body.blocks[block.0].statements[begin..],
                span,
            )?;
            let (end, invoke, retire) = match (operations, auxiliary, already_ended) {
                ([invoke, retire], None, true) => (None, invoke, retire),
                ([end, invoke, retire], None, false) => (Some(end), invoke, retire),
                ([end, dispose, invoke, retire], Some(aux), false) if matches!(dispose.op, ROp::Drop { owner } if owner == aux) => {
                    (Some(end), invoke, retire)
                }
                _ => return Err(missing()),
            };
            if end.is_some_and(|end| !matches!(end.op, ROp::BorrowEnd { loan } if loan == source))
                || !matches!(&invoke.op, ROp::CallableInvoke { callable, arguments } if *callable == owner && arguments.is_empty())
                || !matches!(retire.op, ROp::Drop { owner: actual } if actual == owner)
            {
                return Err(missing());
            }
            self.goto(join, span)?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn verify_owned_construction(
        &self,
        block: crate::ssa::refine::body::BlockRef,
        prior: Slot,
        live: Slot,
        (f_ty, f_thunk, g_ty, g_thunk): (
            SsaTypeId,
            crate::ssa::model::FunctionId,
            SsaTypeId,
            crate::ssa::model::FunctionId,
        ),
        (g_symbol, xs_symbol): (UnitSymbolId, UnitSymbolId),
        marker: Option<site::Marker>,
        span: Span,
    ) -> Result<(), LoweringError> {
        let miss = || error(LoweringErrorKind::MissingFact, span);
        let ops = &self.body.blocks[block.0].statements;
        let slot_of = |pos: usize| ops[pos].results.first().copied().ok_or_else(miss);
        let xs = ops
            .iter()
            .position(|i| matches!(i.op, ROp::ContainerConstruct { .. }))
            .ok_or_else(miss)?;
        let slot = |symbol| self.bindings.get(&symbol).copied().ok_or_else(miss);
        let inner_fields = [slot(xs_symbol)?];
        let g_slot = slot(g_symbol)?;
        let mut outer_fields = Vec::with_capacity(2);
        let marker_slot =
            if let Some(marker) = marker {
                let marker_slot = slot(marker.symbol)?;
                if marker_slot == g_slot
                    || self.body.slots[marker_slot.0] != EntityType::Value(marker.ty)
                {
                    return Err(miss());
                }
                let int_ty = self
                    .inputs
                    .typed
                    .types()
                    .builtin(BuiltinType::Int)
                    .ok_or_else(miss)?;
                if self.ssa_type(int_ty, span)? != marker.ty {
                    return Err(miss());
                }
                let Some((constant_id, constant)) = ops.iter().enumerate().find(|(_, op)| {
                    op.span == marker.initializer && matches!(op.op, ROp::Constant(_))
                }) else {
                    return Err(miss());
                };
                let marker_definition = slot_of(constant_id)?;
                if !ops.iter().skip(constant_id + 1).any(|op| {
                    op.results == [marker_slot]
                        && matches!(op.op, ROp::Alias {source} if source == marker_definition)
                }) || constant.results.as_slice() != [marker_definition]
                {
                    return Err(miss());
                }
                outer_fields.push(marker_slot);
                Some(marker_slot)
            } else {
                None
            };
        outer_fields.push(g_slot);
        let find =
            |ty, target, expected: &[Slot]| -> Result<usize, LoweringError> {
                ops.iter().position(|i| matches!(&i.op,
                ROp::ClosureConstruct { closure, thunk, captures }
                    if *closure == ty && *thunk == target && captures.as_slice() == expected
            )).ok_or_else(miss)
            };
        let g = find(g_ty, g_thunk, &inner_fields)?;
        let f = find(f_ty, f_thunk, &outer_fields)?;
        if let Some(marker) = marker_slot
            && ops
                .iter()
                .any(|op| matches!(op.op,ROp::Drop{owner}if owner==marker))
        {
            return Err(miss());
        }
        let drop = ops
            .iter()
            .position(|i| matches!(i.op, ROp::Drop { owner } if owner == prior))
            .ok_or_else(miss)?;
        let init = ops.iter().position(|i| matches!(i.op, ROp::Alias { source } if Some(source) == ops[f].results.first().copied()) && i.results == [live]).ok_or_else(miss)?;
        let alias = |sym, original| {
            ops.iter().any(|i| {
                matches!(i.op, ROp::Alias { source } if source == original)
                    && self.bindings.get(&sym).is_some_and(|s| i.results == [*s])
            })
        };
        if !(xs < g
            && g < f
            && f < drop
            && drop < init
            && alias(xs_symbol, slot_of(xs)?)
            && alias(g_symbol, slot_of(g)?)
            && self.dead.contains(&g_symbol)
            && self.dead.contains(&xs_symbol))
        {
            return Err(miss());
        }
        Ok(())
    }
}
