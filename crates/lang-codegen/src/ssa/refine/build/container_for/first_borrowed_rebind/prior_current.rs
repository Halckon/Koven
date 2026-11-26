//! Scope-bound physical roles for a rotating pair of owned closure values.
use super::*;
use crate::ssa::model::SsaTypeKind;
use lang_frontend::type_checking::UnitSequentialIterationBinding;
mod site;
#[cfg(test)]
mod tests;
pub(in crate::ssa::refine) use site::accepts;
impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build::container_for) fn lower_prior_current(
        &mut self,
        provider: UnitStatementId,
        body: StatementId,
        at: Span,
    ) -> Result<bool, LoweringError> {
        let Some(site) = site::checked(self.inputs)
            .filter(|site| site.provider == provider && site.body == body)
        else {
            return Ok(false);
        };
        let missing = || error(LoweringErrorKind::MissingFact, at);
        macro_rules! require {
            ($condition:expr) => {
                if !$condition {
                    return Err(missing());
                }
            };
        }

        let site::Site {
            scope,
            f,
            g,
            ga,
            fa,
            rhs,
            first,
            terminals,
            terminal_rows,
            thin,
            captured,
            ..
        } = site;
        let [frame] = self.loops.as_slice() else {
            return Err(missing());
        };
        require!((frame.statement) == (provider));
        let seq = frame.seq_for.ok_or_else(missing)?;
        require!(
            (self
                .inputs
                .ordinary_iteration(provider)
                .ok_or_else(missing)?
                .descriptor()
                .binding())
                == (&UnitSequentialIterationBinding::Discard)
        );
        let block = self.block.ok_or_else(missing)?;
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
                let compare = b.statements.iter().find(|op| op.results == [*condition])?;
                match compare.op {
                    ROp::Compare {
                        operator: ComparisonOperator::LessThan,
                        left,
                        right,
                    } if *when_true == block && *when_false != block && left == seq.cursor => {
                        Some((right, *when_false))
                    }
                    _ => None,
                }
            })
            .ok_or_else(missing)?;
        let [thin_f, thin_g] = [
            *self.bindings.get(&f).ok_or_else(missing)?,
            *self.bindings.get(&g).ok_or_else(missing)?,
        ];
        require!((thin_f) != (thin_g));
        require!(self.body.slots[thin_f.0] == EntityType::Value(thin));
        require!(matches!(
            self.types.ssa_types.get(thin.index()),
            Some(SsaTypeKind::FunctionPointer { .. })
        ));
        require!(
            matches!(self.types.ssa_types.get(captured.index()),Some(SsaTypeKind::ConcreteClosure{captures,..}) if captures.len()==1)
        );
        require!(
            self.collect_drops(UnitDropPoint::AfterExpression(rhs))
                .is_empty()
        );
        let start = self.body.blocks[block.0].statements.len();
        self.nested_borrowed_rebind.first = Some((fa, f, thin, captured));
        let outcome = self.statement(body);
        self.nested_borrowed_rebind.first = None;
        require!(matches!(outcome?, Lowered::Unit));
        require!((self.block) == (Some(block)));
        require!(self.consumed_drops.contains(&first.row));
        let [fresh, previous] = [
            *self.bindings.get(&f).ok_or_else(missing)?,
            *self.bindings.get(&g).ok_or_else(missing)?,
        ];
        require!((fresh) != (previous));
        require!((fresh) != (thin_f));
        require!((self.body.slots[fresh.0]) == (EntityType::Value(captured)));
        let ops = &self.body.blocks[block.0].statements[start..];
        let at_op = |pattern: &dyn Fn(&ROp) -> bool| ops.iter().position(|s| pattern(&s.op));
        let old_g =
            at_op(&|op| matches!(op,ROp::Drop{owner}if *owner==thin_g)).ok_or_else(missing)?;
        let ctor = at_op(&|op| matches!(op, ROp::ContainerConstruct { .. })).ok_or_else(missing)?;
        let new_f =
            at_op(&|op| matches!(op,ROp::ClosureConstruct{closure,..}if *closure==captured))
                .ok_or_else(missing)?;
        let ROp::ClosureConstruct { captures, .. } = &ops[new_f].op else {
            return Err(missing());
        };
        let [donor] = captures.as_slice() else {
            return Err(missing());
        };
        let first_xs = *ops[ctor].results.first().ok_or_else(missing)?;
        let first_f_result = *ops[new_f].results.first().ok_or_else(missing)?;
        let g_commit = ops
            .iter()
            .position(|op| {
                op.results == [previous]
                    && matches!(op.op,ROp::Alias{source} if alias_root(ops,source,thin_f)==Some(thin_f))
            })
            .ok_or_else(missing)?;
        let f_commit = ops
            .iter()
            .position(|op| {
                op.results == [fresh]
                    && matches!(op.op,ROp::Alias{source} if alias_root(ops,source,thin_f)==Some(first_f_result))
            })
            .ok_or_else(missing)?;
        require!(alias_root(ops, *donor, thin_f) == Some(first_xs));
        require!(old_g < g_commit && g_commit < new_f && ctor < new_f && new_f < f_commit);
        require!(
            !ops.iter().any(
                |i| matches!(i.op,ROp::Drop{owner}if [thin_f,*donor,first_xs].contains(&owner))
            )
        );
        // Second guarded edge has captured f and thin g. Do not feed this
        // pair back to the initial header with its two thin slot types.
        let one_check = self.body.block();
        let second_body = self.body.block();
        let one_exit = self.body.block();
        // This boundary changes f's physical layout. Keep the first-body
        // definitions in its predecessor, rather than folding the pins into
        // upward-exposed first-body uses.
        self.body.blocks[one_check.0].preserve_header = true;
        require!((zero) != (one_exit));
        for next in [one_check, second_body, one_exit] {
            self.body.blocks[next.0]
                .pinned
                .extend([fresh, previous, seq.source_loan]);
        }
        let advance = self.value(
            ROp::Binary {
                operator: BinaryOperator::Add,
                left: seq.cursor,
                right: seq.step,
            },
            EntityType::Value(seq.int_ty),
            at,
        )?;
        self.push(ROp::Alias { source: advance }, vec![seq.cursor], at)?;
        self.goto(one_check, at)?;
        let mark = self.enter(one_check);
        self.leave_unclaimed(mark, at)?;
        let boolean = self
            .inputs
            .typed
            .types()
            .builtin(lang_frontend::type_checking::BuiltinType::Boolean)
            .ok_or_else(missing)?;
        let has_next = self.value(
            ROp::Compare {
                operator: ComparisonOperator::LessThan,
                left: seq.cursor,
                right: length,
            },
            EntityType::Value(self.ssa_type(boolean, at)?),
            at,
        )?;
        self.terminate(
            RTerm::Branch {
                condition: has_next,
                when_true: second_body,
                when_false: one_exit,
            },
            at,
        )?;
        let mark = self.enter(second_body);
        self.leave_unclaimed(mark, at)?;
        let element_ty = super::inner_provider_elem_type(self, seq.elem_loan, at)?;
        let element = self.value(
            ROp::ContainerElementPlace {
                owner: seq.source_loan,
                index: seq.cursor,
            },
            EntityType::Place(element_ty),
            at,
        )?;
        let loan = self.value(
            ROp::BorrowBegin {
                place: element,
                kind: LoanKind::Shared,
            },
            self.body.slots[seq.elem_loan.0],
            at,
        )?;
        self.loops
            .last_mut()
            .ok_or_else(missing)?
            .seq_for
            .as_mut()
            .ok_or_else(missing)?
            .elem_loan = loan;

        let EntityType::Value(thin_g_ty) = self.body.slots[previous.0] else {
            return Err(missing());
        };
        let row = first;
        self.nested_borrowed_rebind.continuation = Some((row, previous));
        self.nested_borrowed_rebind.first = Some((ga, g, thin_g_ty, captured));
        let next = self.statement(body);
        self.nested_borrowed_rebind.first = None;
        require!(matches!(next?, Lowered::Unit));
        require!(self.nested_borrowed_rebind.continuation.is_none());
        require!((self.block) == (Some(second_body)));
        let [next_f, next_g] = [
            *self.bindings.get(&f).ok_or_else(missing)?,
            *self.bindings.get(&g).ok_or_else(missing)?,
        ];
        require!((next_f) != (next_g));
        require!((next_g) != (previous));
        for slot in [next_f, next_g] {
            require!((self.body.slots[slot.0]) == (EntityType::Value(captured)));
        }
        let ops = &self.body.blocks[second_body.0].statements;
        let locate = |pattern: &dyn Fn(&ROp) -> bool| ops.iter().position(|s| pattern(&s.op));
        let old_g =
            locate(&|op| matches!(op,ROp::Drop{owner}if *owner==previous)).ok_or_else(missing)?;
        let new_xs =
            locate(&|op| matches!(op, ROp::ContainerConstruct { .. })).ok_or_else(missing)?;
        let value =
            locate(&|op| matches!(op,ROp::ClosureConstruct{closure,..}if *closure==captured))
                .ok_or_else(missing)?;
        let ROp::ClosureConstruct { captures, .. } = &ops[value].op else {
            return Err(missing());
        };
        let [donor] = captures.as_slice() else {
            return Err(missing());
        };
        let second_xs = *ops[new_xs].results.first().ok_or_else(missing)?;
        let second_f = *ops[value].results.first().ok_or_else(missing)?;
        let installed_g = ops
            .iter()
            .position(|op| {
                op.results == [next_g]
                    && matches!(op.op,ROp::Alias{source:s} if alias_root(ops,s,fresh)==Some(fresh))
            })
            .ok_or_else(missing)?;
        let installed_f = ops
            .iter()
            .position(|op| {
                op.results == [next_f]
                    && matches!(op.op,ROp::Alias{source:s} if alias_root(ops,s,fresh)==Some(second_f))
            })
            .ok_or_else(missing)?;
        require!(alias_root(ops, *donor, fresh) == Some(second_xs));
        require!((first_xs) != (second_xs));
        require!((first_f_result) != (second_f));
        require!(
            old_g < installed_g && installed_g < value && new_xs < value && value < installed_f
        );
        require!(!ops.iter().any(|op|matches!(op.op,ROp::Drop{owner} if [fresh,next_g,*donor,second_xs].contains(&owner))));
        let steady = self.body.block();
        let repeat = self.body.block();
        let full_exit = self.body.block();
        let join = self.body.block();
        for role in [steady, repeat, full_exit] {
            self.body.blocks[role.0]
                .pinned
                .extend([next_f, next_g, seq.source_loan]);
        }
        self.body.blocks[steady.0].preserve_header = true;
        let advance = |builder: &mut Builder<'_, '_>| {
            let next = builder.value(
                ROp::Binary {
                    operator: BinaryOperator::Add,
                    left: seq.cursor,
                    right: seq.step,
                },
                EntityType::Value(seq.int_ty),
                at,
            )?;
            builder.push(ROp::Alias { source: next }, vec![seq.cursor], at)
        };
        advance(self)?;
        self.goto(steady, at)?;
        let mark = self.enter(steady);
        self.leave_unclaimed(mark, at)?;
        let condition = self.value(
            ROp::Compare {
                operator: ComparisonOperator::LessThan,
                left: seq.cursor,
                right: length,
            },
            EntityType::Value(self.ssa_type(boolean, at)?),
            at,
        )?;
        self.terminate(
            RTerm::Branch {
                condition,
                when_true: repeat,
                when_false: full_exit,
            },
            at,
        )?;
        let mark = self.enter(repeat);
        self.leave_unclaimed(mark, at)?;
        let elem = self.value(
            ROp::ContainerElementPlace {
                owner: seq.source_loan,
                index: seq.cursor,
            },
            EntityType::Place(element_ty),
            at,
        )?;
        let loan = self.value(
            ROp::BorrowBegin {
                place: elem,
                kind: LoanKind::Shared,
            },
            self.body.slots[seq.elem_loan.0],
            at,
        )?;
        self.loops
            .last_mut()
            .ok_or_else(missing)?
            .seq_for
            .as_mut()
            .ok_or_else(missing)?
            .elem_loan = loan;
        self.nested_borrowed_rebind.continuation = Some((row, next_g));
        require!(matches!(self.statement(body)?, Lowered::Unit));
        require!(self.nested_borrowed_rebind.continuation.is_none());
        require!((self.block) == (Some(repeat)));
        require!(
            ([
                *self.bindings.get(&f).ok_or_else(missing)?,
                *self.bindings.get(&g).ok_or_else(missing)?
            ]) == ([next_f, next_g])
        );
        let ops = &self.body.blocks[repeat.0].statements;
        let get = |predicate: &dyn Fn(&crate::ssa::refine::body::RStmt) -> bool| {
            ops.iter().position(predicate)
        };
        let old_drop =
            get(&|op| matches!(op.op,ROp::Drop{owner}if owner==next_g)).ok_or_else(missing)?;
        let saved =
            get(&|op| matches!(op.op,ROp::Alias{source}if source==next_f)).ok_or_else(missing)?;
        let installed_g = get(&|op| op.results == [next_g]).ok_or_else(missing)?;
        let xs_new =
            get(&|op| matches!(op.op, ROp::ContainerConstruct { .. })).ok_or_else(missing)?;
        let new_closure =
            get(&|op| matches!(op.op,ROp::ClosureConstruct{closure,..}if closure==captured))
                .ok_or_else(missing)?;
        let installed_f = get(&|op| op.results == [next_f]).ok_or_else(missing)?;
        let steady_xs = *ops[xs_new].results.first().ok_or_else(missing)?;
        let steady_f = *ops[new_closure].results.first().ok_or_else(missing)?;
        require!(
            matches!(ops[installed_g].op,ROp::Alias{source}if alias_root(ops,source,next_f)==Some(next_f))
        );
        require!(matches!(ops[installed_f].op,ROp::Alias{source}if source==steady_f));
        let ROp::ClosureConstruct { captures, .. } = &ops[new_closure].op else {
            return Err(missing());
        };
        require!(
            matches!(captures.as_slice(),[capture] if alias_root(ops,*capture,next_f)==Some(steady_xs))
        );
        require!(
            saved < old_drop
                && old_drop < installed_g
                && installed_g < new_closure
                && xs_new < new_closure
                && new_closure < installed_f
        );
        require!(
            !ops.iter()
                .any(|op| matches!(op.op,ROp::Drop{owner}if owner!=next_g))
        );
        advance(self)?;
        self.goto(steady, at)?;

        let frame = self.loops.pop().ok_or_else(missing)?;
        for (ordinal, (edge, roles)) in [
            (zero, [thin_g, thin_f]),
            (one_exit, [previous, fresh]),
            (full_exit, [next_g, next_f]),
        ]
        .into_iter()
        .enumerate()
        {
            self.bindings.insert(g, roles[0]);
            self.bindings.insert(f, roles[1]);
            self.loops.push(frame);
            let mark = self.enter(edge);
            self.leave_unclaimed(mark, at)?;
            let begin = self.body.blocks[edge.0].statements.len();
            self.drops(UnitDropPoint::LoopExit(provider))?;
            self.loops.pop();
            for (i, stmt) in terminals.into_iter().enumerate() {
                if ordinal != 0 {
                    self.nested_borrowed_rebind.continuation = Some((terminal_rows[i], roles[i]));
                }
                require!(matches!(self.statement(stmt)?, Lowered::Unit));
                require!(self.nested_borrowed_rebind.continuation.is_none());
            }
            let [end, call_g, drop_g, call_f, drop_f] =
                &self.body.blocks[edge.0].statements[begin..]
            else {
                return Err(missing());
            };
            require!(matches!(end.op,ROp::BorrowEnd{loan}if loan==seq.source_loan));
            for (call, drop, role) in [(call_g, drop_g, roles[0]), (call_f, drop_f, roles[1])] {
                require!(
                    matches!(&call.op,ROp::CallableInvoke{callable,arguments}if *callable==role && arguments.is_empty())
                );
                require!(matches!(drop.op,ROp::Drop{owner}if owner==role));
            }
            self.goto(join, at)?;
        }
        let sid = |id| UnitStatementId::new(self.inputs.source_unit, id);
        self.nested_borrowed_rebind.pair_terminal = Some((sid(scope), terminals.map(sid), 0));
        let mark = self.enter(join);
        self.leave_unclaimed(mark, at)?;
        Ok(true)
    }
}

// Resolve only normal local moves; stop at the actual incoming owner even
// when its lexical slot has since acquired a different definition in this block.
fn alias_root(
    ops: &[crate::ssa::refine::body::RStmt],
    mut slot: Slot,
    incoming: Slot,
) -> Option<Slot> {
    for _ in 0..ops.len() {
        if slot == incoming {
            return Some(slot);
        }
        let Some(op) = ops.iter().find(|op| op.results == [slot]) else {
            return Some(slot);
        };
        match op.op {
            ROp::Alias { source } => slot = source,
            _ => return Some(slot),
        }
    }
    None
}
