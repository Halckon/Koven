//! Closed named-provider carrier for a branch-selected nested owning environment.
use super::*;
use crate::ssa::refine::body::BlockRef;
use lang_frontend::parser::AssignmentOperator;
mod site;
pub(in crate::ssa::refine) use site::checked_first_body;

/// IDs supplied by an exact source-site matcher, independently checked at use.
#[derive(Clone, Copy)]
pub(in crate::ssa) struct SelectedListSite {
    pub(super) provider: UnitStatementId,
    pub(super) body: StatementId,
    pub(super) initialize: StatementId,
    pub(super) choice: StatementId,
    pub(super) form_inner: StatementId,
    pub(super) flag: UnitSymbolId,
    pub(super) xs: UnitSymbolId,
    pub(super) prior: UnitSymbolId,
    pub(super) inner: UnitExpressionId,
    pub(super) inner_symbol: UnitSymbolId,
    pub(super) form_outer: StatementId,
    pub(super) outer: UnitExpressionId,
    pub(super) outer_symbol: UnitSymbolId,
    pub(super) transfer: StatementId,
    pub(super) assignment: UnitExpressionId,
    pub(super) scope: UnitStatementId,
    pub(super) terminal: UnitStatementId,
    pub(super) call: UnitExpressionId,
}

impl Builder<'_, '_> {
    pub(super) fn lower_selected_list_body(
        &mut self,
        proof: SelectedListSite,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let SelectedListSite {
            provider,
            body: _,
            initialize,
            choice,
            form_inner,
            flag,
            xs,
            prior,
            inner,
            ..
        } = proof;
        let miss = || error(LoweringErrorKind::MissingFact, span);
        let ast = self.inputs.parsed.ast();
        let expr = |id| ast.expressions().get(id).ok().ok_or_else(miss);
        let stmt = |id| ast.statements().get(id).ok().ok_or_else(miss);
        let ref_at = |id| {
            let n = expr(id)?;
            if !matches!(n.payload(), Expression::Name) {
                return Err(miss());
            }
            self.inputs
                .references
                .get(&(n.span().start(), n.span().end()))
                .copied()
                .ok_or_else(miss)
        };
        let Statement::Expression {
            expression: control,
        } = stmt(choice)?.payload()
        else {
            return Err(miss());
        };
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = expr(*control)?.payload()
        else {
            return Err(miss());
        };
        if ref_at(*condition)? != flag {
            return Err(miss());
        }
        let mut ends = Vec::new();
        let mut rhs_spans = Vec::new();
        for (index, arm) in [*then_branch, *other].into_iter().enumerate() {
            let Statement::ControlBody { elements } = stmt(arm)?.payload() else {
                return Err(miss());
            };
            let [item] = elements.as_slice() else {
                return Err(miss());
            };
            let Statement::Expression {
                expression: assignment,
            } = stmt(*item)?.payload()
            else {
                return Err(miss());
            };
            let Expression::Assignment {
                target,
                value,
                operator: AssignmentOperator::Assign,
                ..
            } = expr(*assignment)?.payload()
            else {
                return Err(miss());
            };
            let typed = self
                .inputs
                .typed
                .assignment(self.unit(*assignment))
                .ok_or_else(miss)?;
            if !typed.falls_through()
                || typed.target() != self.unit(*target)
                || typed.value() != self.unit(*value)
                || ref_at(*target)? != xs
                || self.inputs.typed.symbol_type(xs) != Some(typed.target_type())
            {
                return Err(miss());
            }
            let container = self
                .inputs
                .typed
                .container_construction(self.unit(*value))
                .ok_or_else(miss)?;
            if container.kind() != lang_frontend::type_checking::ContainerConstructionKind::ListForm
                || container.container() != SequentialContainerKind::List
                || container.parameter_modes().len() != 1
            {
                return Err(miss());
            }
            let rows = self.collect_drops(UnitDropPoint::BranchExit {
                control: self.unit(*control),
                branch: index,
            });
            let [row] = rows.as_slice() else {
                return Err(miss());
            };
            if row.1 != UnitDropTarget::Named(prior) {
                return Err(miss());
            }
            ends.push(*row);
            rhs_spans.push(expr(*value)?.span());
        }
        if ends[0].0 == ends[1].0 || rhs_spans[0] == rhs_spans[1] {
            return Err(miss());
        }
        let Some(frame) = self
            .loops
            .last()
            .filter(|f| f.statement == provider)
            .and_then(|f| f.seq_for)
        else {
            return Err(miss());
        };
        let active = self.inputs.ordinary_iteration(provider).ok_or_else(miss)?;
        if active.descriptor().binding()
            != &lang_frontend::type_checking::UnitSequentialIterationBinding::Name(flag)
            || self.borrowed.get(&flag) != Some(&frame.elem_loan)
            || self
                .inputs
                .typed
                .types()
                .get(active.descriptor().element_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        {
            return Err(miss());
        }
        let prior_slot = *self.bindings.get(&prior).ok_or_else(miss)?;
        let inner_plan = self.inputs.callables.get(&inner).ok_or_else(miss)?;
        let [capture] = inner_plan.captures.as_slice() else {
            return Err(miss());
        };
        if capture.symbol != xs
            || capture.mode != ClosureCaptureMode::Owned
            || capture.effect != ClosureCaptureEffect::Move
        {
            return Err(miss());
        }
        let (layout, thunk) = (inner_plan.callable, inner_plan.thunk);
        let entry = self.current(span)?;
        let init_start = self.body.blocks[entry.0].statements.len();
        if self.statement(initialize)? != Lowered::Unit || self.current(span)? != entry {
            return Err(miss());
        }
        let old = *self.bindings.get(&xs).ok_or_else(miss)?;
        let init_ops = &self.body.blocks[entry.0].statements[init_start..];
        let allocated = init_ops
            .iter()
            .find(|op| matches!(op.op, ROp::ContainerConstruct { .. }))
            .and_then(|op| op.results.first())
            .copied()
            .ok_or_else(miss)?;
        let alias = init_ops
            .iter()
            .position(|op| {
                op.results == [old] && matches!(op.op, ROp::Alias { source } if source == allocated)
            })
            .ok_or_else(miss)?;
        if init_ops
            .iter()
            .skip(alias + 1)
            .filter(|op| matches!(op.op, ROp::Drop { owner } if owner == old))
            .count()
            != 1
        {
            return Err(miss());
        }
        if self.statement(choice)? != Lowered::Unit {
            return Err(miss());
        }
        let join = self.current(span)?;
        let selected = *self.bindings.get(&xs).ok_or_else(miss)?;
        let RTerm::Branch {
            condition: selector,
            when_true,
            when_false,
        } = &self.body.blocks[entry.0]
            .terminator
            .as_ref()
            .ok_or_else(miss)?
            .0
        else {
            return Err(miss());
        };
        if !self.body.blocks[entry.0].statements.iter().any(|op| {
            op.results == [*selector]
                && matches!(op.op, ROp::ReadLoan { loan } if loan == frame.elem_loan)
        }) {
            return Err(miss());
        }
        let check = |block: BlockRef, index: usize| {
            let b = &self.body.blocks[block.0];
            let built = b.statements.iter().find(|op| {
                op.span == rhs_spans[index] && matches!(op.op, ROp::ContainerConstruct { .. })
            })?;
            let [value] = built.results.as_slice() else {
                return None;
            };
            if !matches!(&b.terminator.as_ref()?.0, RTerm::Goto(target) if *target == join)
                || !b.statements.iter().any(|op| {
                    op.results == [selected]
                        && matches!(op.op, ROp::Alias {source} if source == *value)
                })
                || b.statements
                    .iter()
                    .filter(|op| matches!(op.op, ROp::Drop { owner } if owner == prior_slot))
                    .count()
                    != 1
                || !self.consumed_drops.contains(&ends[index].0)
            {
                return None;
            }
            Some(*value)
        };
        if check(*when_true, 0).ok_or_else(miss)? == check(*when_false, 1).ok_or_else(miss)? {
            return Err(miss());
        }
        let begin = self.body.blocks[join.0].statements.len();
        if self.statement(form_inner)? != Lowered::Unit || self.current(span)? != join {
            return Err(miss());
        }
        let formed = self.body.blocks[join.0].statements[begin..].iter().find(|op|
            matches!(&op.op, ROp::ClosureConstruct { closure, thunk: actual, captures } if *closure == layout && *actual == thunk && captures.as_slice() == [selected])
        ).and_then(|op| op.results.first()).copied().ok_or_else(miss)?;
        if !self.dead.contains(&xs) {
            return Err(miss());
        }
        Ok(formed)
    }
}

#[cfg(test)]
mod tests;

impl Builder<'_, '_> {
    fn lower_selected_list_commit(
        &mut self,
        proof: SelectedListSite,
        phase: CommitPhase,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let miss = || error(LoweringErrorKind::MissingFact, span);
        let prior = *self.bindings.get(&proof.prior).ok_or_else(miss)?;
        let EntityType::Value(prior_ty) = self.body.slots[prior.0] else {
            return Err(miss());
        };
        let g_formed = self.lower_selected_list_body(proof, span)?;
        let join = self.current(span)?;
        let g = *self.bindings.get(&proof.inner_symbol).ok_or_else(miss)?;
        if !self.dead.contains(&proof.prior)
            || self.dead.contains(&proof.inner_symbol)
            || !self.body.blocks[join.0].statements.iter().any(|op| {
                op.results == [g] && matches!(op.op, ROp::Alias { source } if source == g_formed)
            })
        {
            return Err(miss());
        }
        let outer = self.inputs.callables.get(&proof.outer).ok_or_else(miss)?;
        let [field] = outer.captures.as_slice() else {
            return Err(miss());
        };
        if field.symbol != proof.inner_symbol
            || field.mode != ClosureCaptureMode::Owned
            || field.effect != ClosureCaptureEffect::Move
            || self.body.slots[g.0] != EntityType::Value(field.ty)
            || (prior_ty == outer.callable) != matches!(phase, CommitPhase::Steady)
        {
            return Err(miss());
        }
        let (layout, thunk) = (outer.callable, outer.thunk);
        let begin = self.body.blocks[join.0].statements.len();
        if self.statement(proof.form_outer)? != Lowered::Unit
            || self.current(span)? != join
            || !self.dead.contains(&proof.inner_symbol)
        {
            return Err(miss());
        }
        let outer_local = *self.bindings.get(&proof.outer_symbol).ok_or_else(miss)?;
        let ops = &self.body.blocks[join.0].statements[begin..];
        let node = ops
            .iter()
            .find(|op| {
                matches!(&op.op, ROp::ClosureConstruct {
            closure, thunk: actual, captures
        } if *closure == layout && *actual == thunk && captures.as_slice() == [g])
            })
            .ok_or_else(miss)?;
        let [constructed] = node.results.as_slice() else {
            return Err(miss());
        };
        if !ops.iter().any(|op| {
            op.results == [outer_local]
                && matches!(op.op, ROp::Alias { source } if source == *constructed)
        }) || self.dead.contains(&proof.outer_symbol)
        {
            return Err(miss());
        }

        // Existing physical type-change authorization, but no synthesized
        // AfterExpression retirement: both real source arms already ended prior.
        if matches!(phase, CommitPhase::Thin) {
            self.nested_borrowed_rebind.first =
                Some((proof.assignment, proof.prior, prior_ty, layout));
        }
        let assigned = self.statement(proof.transfer);
        self.nested_borrowed_rebind.first = None;
        if assigned? != Lowered::Unit
            || self.current(span)? != join
            || !self.dead.contains(&proof.outer_symbol)
            || self.dead.contains(&proof.prior)
        {
            return Err(miss());
        }
        let installed = *self.bindings.get(&proof.prior).ok_or_else(miss)?;
        let actual = &self.body.blocks[join.0].statements[begin..];
        if (installed == prior) != matches!(phase, CommitPhase::Steady) || self.body.slots[installed.0] != EntityType::Value(layout)
            || !actual.iter().any(|op| op.results == [installed] && matches!(op.op, ROp::Alias { source } if source == outer_local))
            || actual.iter().any(|op| matches!(op.op, ROp::Drop { owner } if [prior, g, outer_local, installed].contains(&owner)))
        { return Err(miss()); }

        let live_loan = *self.borrowed.get(&proof.flag).ok_or_else(miss)?;
        let fallthrough = UnitDropPoint::AfterStatement(UnitStatementId::new(
            self.inputs.source_unit,
            proof.body,
        ));
        let plan = self
            .inputs
            .ordinary_iteration(proof.provider)
            .ok_or_else(miss)?;
        let mut exits = plan.exits().iter().filter(|exit| {
            exit.point() == fallthrough && exit.kind() == UnitIterationExitKind::Fallthrough
        });
        let fall = exits.next().ok_or_else(miss)?;
        if exits.next().is_some() {
            return Err(miss());
        }
        use lang_frontend::ownership_checking::UnitIterationCleanupAction as Action;
        // Named binding can have an explicit EndBinding row, but the actual
        // element loan must be ended only once and no owner is retired here.
        if !matches!(fall.actions(), [Action::EndElement(provider)] if *provider == proof.provider)
            && !matches!(fall.actions(), [Action::EndBinding { statement, symbol }, Action::EndElement(provider)]
                if *statement == proof.provider && *symbol == proof.flag && *provider == proof.provider)
        {
            return Err(miss());
        }
        let cleanup = self.body.blocks[join.0].statements.len();
        self.drops(fallthrough)?;
        let [end] = &self.body.blocks[join.0].statements[cleanup..] else {
            return Err(miss());
        };
        if !matches!(end.op, ROp::BorrowEnd { loan } if loan == live_loan) {
            return Err(miss());
        }
        Ok(installed)
    }
}

#[derive(Clone, Copy)]
enum CommitPhase {
    Thin,
    Steady,
}

impl Builder<'_, '_> {
    pub(super) fn lower_selected_list_complete(
        &mut self,
        proof: SelectedListSite,
        span: Span,
    ) -> Result<(), LoweringError> {
        let miss = || error(LoweringErrorKind::MissingFact, span);
        let start = self.current(span)?;
        let seq = self
            .loops
            .last()
            .filter(|frame| frame.statement == proof.provider)
            .and_then(|frame| frame.seq_for)
            .ok_or_else(miss)?;
        let mut bounds = self.body.blocks.iter().filter_map(|block| {
            let (
                RTerm::Branch {
                    condition,
                    when_true,
                    when_false,
                },
                _,
            ) = block.terminator.as_ref()?
            else {
                return None;
            };
            let test = block
                .statements
                .iter()
                .find(|op| op.results == [*condition])?;
            match test.op {
                ROp::Compare {
                    operator: ComparisonOperator::LessThan,
                    left,
                    right,
                } if *when_true == start && *when_false != start && left == seq.cursor => {
                    Some((right, *when_false))
                }
                _ => None,
            }
        });
        let (length, zero) = bounds.next().ok_or_else(miss)?;
        let thin = *self.bindings.get(&proof.prior).ok_or_else(miss)?;
        if bounds.next().is_some() || !self.body.blocks.iter().flat_map(|block| &block.statements)
            .any(|op| op.results == [length] && matches!(op.op, ROp::ContainerLength { owner } if owner == seq.source_loan))
        { return Err(miss()); }
        let before = self.consumed_drops.clone();
        let carried = self.lower_selected_list_commit(proof, CommitPhase::Thin, span)?;
        let choice = self
            .inputs
            .parsed
            .ast()
            .statements()
            .get(proof.choice)
            .ok()
            .ok_or_else(miss)?;
        let Statement::Expression {
            expression: control,
        } = choice.payload()
        else {
            return Err(miss());
        };
        let points = [
            (
                UnitDropPoint::AfterStatement(UnitStatementId::new(
                    self.inputs.source_unit,
                    proof.initialize,
                )),
                proof.xs,
            ),
            (
                UnitDropPoint::BranchExit {
                    control: self.unit(*control),
                    branch: 0,
                },
                proof.prior,
            ),
            (
                UnitDropPoint::BranchExit {
                    control: self.unit(*control),
                    branch: 1,
                },
                proof.prior,
            ),
        ];
        let rows: Vec<_> = self.consumed_drops.difference(&before).copied().collect();
        if rows.len() != points.len()
            || points.into_iter().any(|(point, root)| {
                rows.iter()
                    .filter(|&&idx| {
                        self.inputs.owned.drops().get(idx).is_some_and(|fact| {
                            fact.point() == point
                                && fact.target() == UnitDropTarget::Named(root)
                                && !fact.is_conditional_temporary()
                        })
                    })
                    .count()
                    != 1
            })
        {
            return Err(miss());
        }

        // The completed first body defined these exact lexical locals; the
        // first commit proved their physical roles: selected xs moved into g,
        // g moved into next, and next moved into f. The builder retains their
        // symbol-to-slot entries for receipts, but none of them is a live owner.
        // Project out just those dead lexical bindings before the outgoing edge
        // copies the dead set into the new body's entry.
        self.sync_dead();
        let locals = [proof.xs, proof.inner_symbol, proof.outer_symbol];
        let mut retired = std::collections::BTreeSet::new();
        let current = self.current(span)?;
        let first_ops = &self.body.blocks[current.0].statements;
        for local in locals {
            let slot = *self.bindings.get(&local).ok_or_else(miss)?;
            if local == proof.prior
                || local == proof.flag
                || !self.dead.contains(&local)
                || self.borrowed.contains_key(&local)
                || [carried, seq.source_loan, seq.elem_loan, seq.cursor].contains(&slot)
                || !retired.insert(slot)
                || !matches!(self.body.slots[slot.0], EntityType::Value(_))
            {
                return Err(miss());
            }
            // g and next were formed/aliased in the trusted commit block; xs
            // has its two independently verified reaching arm definitions.
            if local != proof.xs
                && !first_ops
                    .iter()
                    .any(|op| op.results == [slot] && matches!(op.op, ROp::Alias { .. }))
            {
                return Err(miss());
            }
        }
        if self.dead.contains(&proof.prior) || self.bindings.get(&proof.prior) != Some(&carried) {
            return Err(miss());
        }
        for local in locals {
            self.bindings.remove(&local);
            self.dead.remove(&local);
        }

        // Same physical carrier outline used by the existing nested-loop path.
        // The two real incoming f phases are different; branch rows are cloned
        // for this emitted steady instance only, never republished as FE facts.
        let steady = self.body.block();
        let next_body = self.body.block();
        let exhausted = self.body.block();
        for block in [steady, next_body, exhausted] {
            self.body.blocks[block.0]
                .pinned
                .extend([carried, seq.source_loan]);
        }
        self.body.blocks[steady.0].preserve_header = true;
        self.advance_owned_carrier_cursor(seq, span)?;
        self.goto(steady, span)?;
        let mark = self.enter(steady);
        self.leave_unclaimed(mark, span)?;
        let boolean = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::Boolean)
            .ok_or_else(miss)?;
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
                when_true: next_body,
                when_false: exhausted,
            },
            span,
        )?;
        let mark = self.enter(next_body);
        self.leave_unclaimed(mark, span)?;
        let EntityType::Loan {
            kind: LoanKind::Shared,
            target,
        } = self.body.slots[seq.elem_loan.0]
        else {
            return Err(miss());
        };
        let place = self.value(
            ROp::ContainerElementPlace {
                owner: seq.source_loan,
                index: seq.cursor,
            },
            EntityType::Place(target),
            span,
        )?;
        let loan = self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )?;
        if loan == seq.elem_loan || self.bindings.get(&proof.prior) != Some(&carried) {
            return Err(miss());
        }
        self.sync_dead();
        if locals
            .iter()
            .any(|local| self.bindings.contains_key(local) || self.dead.contains(local))
            || self.dead.contains(&proof.prior)
        {
            return Err(miss());
        }
        self.borrowed.insert(proof.flag, loan);
        self.loops
            .last_mut()
            .and_then(|frame| frame.seq_for.as_mut())
            .ok_or_else(miss)?
            .elem_loan = loan;
        for row in &rows {
            if !self.consumed_drops.remove(row) {
                return Err(miss());
            }
        }
        let live = self.lower_selected_list_commit(proof, CommitPhase::Steady, span)?;
        if live != carried || rows.iter().any(|row| !self.consumed_drops.contains(row)) {
            return Err(miss());
        }
        self.advance_owned_carrier_cursor(seq, span)?;
        self.goto(steady, span)?;

        let plan = self
            .inputs
            .ordinary_iteration(proof.provider)
            .ok_or_else(miss)?;
        let exit_point = UnitDropPoint::LoopExit(proof.provider);
        let mut exits = plan.exits().iter().filter(|edge| {
            edge.point() == exit_point && edge.kind() == UnitIterationExitKind::Exhaustion
        });
        let terminal_exit = exits.next().ok_or_else(miss)?;
        use lang_frontend::ownership_checking::UnitIterationCleanupAction as Action;
        if exits.next().is_some()
            || terminal_exit.actions()
                != [
                    Action::FinishProvider(proof.provider),
                    Action::EndSource(proof.provider),
                ]
        {
            return Err(miss());
        }
        let call_point = UnitDropPoint::CallReturn(proof.call);
        let facts = self.collect_drops(call_point);
        let [(ordinal, UnitDropTarget::Named(root), origin)] = facts.as_slice() else {
            return Err(miss());
        };
        if *root != proof.prior
            || self.inputs.owned.drops()[*ordinal].is_conditional_temporary()
            || thin == carried
        {
            return Err(miss());
        }
        let row = Retirement {
            point: call_point,
            row: *ordinal,
            symbol: *root,
            origin: *origin,
        };
        let join = self.body.block();
        self.finish_owned_carrier_exhaustion(
            join,
            proof.provider,
            seq.source_loan,
            [(zero, thin), (exhausted, carried)],
            proof.prior,
            proof.terminal.statement(),
            row,
            span,
        )?;
        self.nested_borrowed_rebind.terminal = Some((proof.scope, proof.terminal));
        let mark = self.enter(join);
        self.leave_unclaimed(mark, span)?;
        Ok(())
    }
}
