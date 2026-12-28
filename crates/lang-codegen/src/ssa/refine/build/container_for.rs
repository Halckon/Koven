//! Loop statements (`loop`, sequential container `for`, `RangeView` `for`, and
//! `Map`/`MutableMap` `for`) and ordered exit cleanup in the refined CFG.
mod advanced_delivery;
pub(in crate::ssa::refine) mod first_borrowed_rebind;
mod mixed_break;
mod named_range_return;
mod retained_provider;
mod selected_owned_loop;
use selected_owned_loop::FirstDelivery;
mod sequential_cursor;
mod unit_terminal;

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    ownership_checking::{
        LoanKind as FrontendLoanKind, UnitDropPoint, UnitDropTarget,
        UnitIterationCleanupAction as Action, UnitIterationSourceAccess, UnitLoanTarget,
    },
    parser::Expression,
    source::Span,
    type_checking::{
        BuiltinType, IterationProvider, UnitSequentialIterationBinding, UnitStatementId,
    },
};

use super::{Builder, LoopFrame, Lowered, MapForFrame, SeqForFrame};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{BinaryOperator, ComparisonOperator, EntityType, LoanKind, ScalarConstant},
    refine::body::{ROp, RTerm},
};

impl Builder<'_, '_> {
    pub(super) fn end_reassigned_loop_views(
        &mut self,
        loop_span: Span,
    ) -> Result<(), LoweringError> {
        if self.active_views.is_empty() {
            return Ok(());
        }
        let mut reassigned = Vec::new();
        // 循环体内原地改写的容器或对象会换掉视图，进入循环前先归还，体内按需重新取得。
        for (expression, node) in self.inputs.parsed.ast().expressions().iter() {
            let span = node.span();
            if loop_span.source_id() == span.source_id()
                && loop_span.start() <= span.start()
                && span.end() <= loop_span.end()
            {
                reassigned.extend(self.mutated_root(expression, node.payload()));
            }
            if loop_span.source_id() == span.source_id()
                && loop_span.start() <= span.start()
                && span.end() <= loop_span.end()
                && let Expression::Assignment { target, .. } = node.payload()
                && !self.is_field_target(*target)
                && !self.is_element_target(*target)
                && !self.is_map_put_target(*target)
                && let Ok((Expression::Name, target_span)) = self.node(*target)
                && let Ok(symbol) = self.reference(target_span)
            {
                reassigned.push(symbol);
            }
        }
        // `&x` 与 `&x.f` 实参都会换掉循环前的非空视图，与直接改写相同。
        for loan in self.inputs.owned.loans() {
            let call = loan.end_span();
            if loan.call().source_unit() == self.inputs.source_unit
                && call.source_id() == loop_span.source_id()
                && loop_span.start() <= call.start()
                && call.end() <= loop_span.end()
                && loan.kind() == FrontendLoanKind::Exclusive
                && let UnitLoanTarget::Place(place) = loan.target()
                && self.active_view(place.root()).is_some()
                && !self.inside_lambda(call)
            {
                reassigned.push(place.root());
            }
        }
        for symbol in reassigned {
            self.end_views_of(symbol, loop_span)?;
        }
        Ok(())
    }

    /// `loop { body }`: its exit is reached only through `break`.
    pub(super) fn loop_statement(
        &mut self,
        statement: StatementId,
        loop_body: StatementId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let statement = UnitStatementId::new(self.inputs.source_unit, statement);
        self.end_reassigned_loop_views(span)?;
        let header = self.body.block();
        let exit = self.body.block();
        self.goto(header, span)?;
        let mark = self.enter(header);
        let exit_temporaries = self.temporaries.clone();
        self.loops.push(LoopFrame {
            statement,
            continue_target: header,
            exit,
            loans: self.pending_call_loans.len(),
            index_loans: self.index_receiver_loans.len(),
            broken: false,
            seq_for: None,
            map_for: None,
        });
        let reached = self.statement(loop_body)? != Lowered::Diverged;
        let frame = self.loops.pop().expect("loop frame pushed above");
        self.leave(mark, span)?;
        if reached {
            self.emit_loop_fallthrough_backedge(frame, span)?;
        }
        // Every `break` already dropped at `LoopExit` on its own path.
        self.temporaries = exit_temporaries;
        let facts = self.collect_drops(UnitDropPoint::LoopExit(statement));
        self.finish_drops(&facts);
        if !frame.broken {
            self.block = None;
            return Ok(Lowered::Diverged);
        }
        self.active_views = self.break_views.remove(&exit).unwrap_or_default();
        let mark = self.enter(exit);
        self.leave_unclaimed(mark, span)?;
        Ok(Lowered::Unit)
    }

    /// Advance the active iteration provider on a normal backedge. Plain and
    /// condition loops have no cursor; their headers resume without a step.
    fn prepare_loop_backedge(&mut self, frame: LoopFrame, span: Span) -> Result<(), LoweringError> {
        match (frame.seq_for, frame.map_for) {
            (None, None) => Ok(()),
            (Some(seq), None) => self.advance_sequential_cursor(seq, span),
            (None, Some(map)) => {
                let next = self.value(
                    ROp::MapIterationNext {
                        source: map.source_loan,
                        cursor: map.cursor,
                    },
                    EntityType::Value(map.cursor_ty),
                    span,
                )?;
                self.push(ROp::Alias { source: next }, vec![map.cursor], span)
            }
            (Some(_), Some(_)) => Err(error(LoweringErrorKind::InvalidModel, span)),
        }
    }

    pub(super) fn emit_loop_fallthrough_backedge(
        &mut self,
        frame: LoopFrame,
        span: Span,
    ) -> Result<(), LoweringError> {
        self.prepare_loop_backedge(frame, span)?;
        self.goto(frame.continue_target, span)
    }

    fn emit_active_loop_fallthrough_backedge(&mut self, span: Span) -> Result<(), LoweringError> {
        let frame = self
            .loops
            .last()
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        self.emit_loop_fallthrough_backedge(frame, span)
    }

    /// `break` / `continue`: pending call loans and views end before drops and branch.
    pub(super) fn loop_jump(
        &mut self,
        expression: ExpressionId,
        is_break: bool,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let frame = self
            .loops
            .last_mut()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        frame.broken |= is_break;
        let frame = *frame;
        let invariant = self.invariant_jump_entry(expression, is_break, frame, span)?;
        let arm_break = self.arm_break_entry(expression, is_break, frame, span)?;
        let loans_boundary = frame.loans.min(self.pending_call_loans.len());
        while self.pending_call_loans.len() > loans_boundary {
            let loan = self
                .pending_call_loans
                .pop()
                .expect("loans boundary checked");
            self.end_short_call_loan(loan, span)?;
        }
        let abandoned_indices = self
            .index_receiver_loans
            .get(frame.index_loans..)
            .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?
            .to_vec();
        self.end_index_receiver_loans(&abandoned_indices, span)?;
        let views_boundary = self.outer_loop_views();
        while self.active_views.len() > views_boundary {
            let view = self.active_views.pop().expect("views boundary checked");
            self.push(ROp::BorrowEnd { loan: view.slot }, Vec::new(), span)?;
        }
        self.drop_interpolation_prefixes(self.loops.len(), span)?;
        self.drops(UnitDropPoint::ControlTransfer(self.unit(expression)))?;
        if !is_break {
            self.prepare_loop_backedge(frame, span)?;
        }
        let mut exit_views = self.active_views.clone();
        if is_break && frame.seq_for.is_none() && frame.map_for.is_none() {
            // This path leaves the loop: owners dying at `LoopExit` drop here, ending any
            // outer view of theirs; the other paths restore their own views.
            for (_, target, fact_span) in
                self.collect_drops(UnitDropPoint::LoopExit(frame.statement))
            {
                if matches!(target, UnitDropTarget::Captured { .. }) {
                    continue;
                }
                let UnitDropTarget::Named(symbol) = target else {
                    return Err(error(LoweringErrorKind::UnsupportedNode, fact_span));
                };
                if !self.dead.insert(symbol) {
                    continue;
                }
                for view in exit_views.iter().rev().filter(|view| view.symbol == symbol) {
                    self.push(ROp::BorrowEnd { loan: view.slot }, Vec::new(), fact_span)?;
                }
                exit_views.retain(|view| view.symbol != symbol);
                let owner = *self
                    .bindings
                    .get(&symbol)
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, fact_span))?;
                self.push(ROp::Drop { owner }, Vec::new(), fact_span)?;
            }
        }
        if is_break {
            self.break_views.insert(frame.exit, exit_views);
        }
        let (target, jump_span) = if is_break {
            let jump_span = if frame.map_for.is_some() {
                self.statement_span(frame.statement.statement())?
            } else {
                span
            };
            (frame.exit, jump_span)
        } else {
            (frame.continue_target, span)
        };
        self.owner_break_edge(self.unit(expression), target, jump_span)?;
        let continued = self.header_continue_edge(
            self.unit(expression),
            is_break,
            (
                frame.statement,
                target,
                frame.seq_for.is_none() && frame.map_for.is_none(),
            ),
            jump_span,
        )?;
        let mixed = self.mixed_header_jump(
            self.unit(expression),
            is_break,
            (
                frame.statement,
                target,
                frame.seq_for.is_none() && frame.map_for.is_none(),
            ),
            jump_span,
        )?;
        let cb = self.cb_break(
            self.unit(expression),
            is_break,
            (
                frame.statement,
                target,
                frame.seq_for.is_none() && frame.map_for.is_none(),
            ),
            jump_span,
        )?;
        self.invariant_jump_exit(invariant.as_ref(), is_break, target, jump_span)?;
        self.arm_mixed_loop_goto(self.unit(expression), frame, is_break, target, jump_span)?;
        self.terminate(RTerm::Goto(target), jump_span)?;
        self.arm_break_emitted(arm_break, target, jump_span)?;
        self.cb_break_emitted(cb, jump_span)?;
        self.header_continue_emitted(continued, jump_span)?;
        self.mixed_header_jump_emitted(mixed, jump_span)?;
        Ok(Lowered::Diverged)
    }

    pub(super) fn for_statement(
        &mut self,
        statement: StatementId,
        source: ExpressionId,
        loop_body: StatementId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let statement_id = UnitStatementId::new(self.inputs.source_unit, statement);
        if self.inputs.owned.map_iteration(statement_id).is_some() {
            return self.map_for(statement, source, loop_body, span);
        }
        if self
            .inputs
            .owned
            .selected_owned_loop(statement_id)
            .is_some()
        {
            return self.sequential_for(statement, source, loop_body, span, None);
        }
        let plan = self
            .inputs
            .ordinary_iteration(statement_id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        match plan.descriptor().provider() {
            IterationProvider::NumericRange(_) => {
                self.numeric_for(statement, source, loop_body, span)
            }
            IterationProvider::Sequential(_) | IterationProvider::RangeView => {
                self.sequential_for(statement, source, loop_body, span, None)
            }
        }
    }

    /// Group expressions register aliases of one slot, but the provider has
    /// only one hidden owner. Its checked identity can be the outer Group
    /// (sequential) or the inner expression (Map).
    fn temporary_iteration_owner(
        &mut self,
        source: ExpressionId,
        target: Option<&UnitLoanTarget>,
        span: Span,
    ) -> Result<Option<super::Slot>, LoweringError> {
        let Some(UnitLoanTarget::Temporary(owner)) = target else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let slot = match self.expression_inner(source)? {
            Lowered::Value(slot) => slot,
            Lowered::Diverged => return Ok(None),
            Lowered::Unit => return Err(error(LoweringErrorKind::MissingFact, span)),
        };
        self.register_temporary(source, slot)?;
        if self.temporaries.get(owner) != Some(&slot)
            || (*owner != self.unit(source) && *owner != self.unit(self.ungrouped_expr(source)?))
        {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        self.clear_temporary_group_aliases(source, *owner, slot)?;
        Ok(Some(slot))
    }

    pub(super) fn sequential_for(
        &mut self,
        statement: StatementId,
        source: ExpressionId,
        loop_body: StatementId,
        span: Span,
        retained: Option<(super::Slot, Span)>,
    ) -> Result<Lowered, LoweringError> {
        let statement_id = UnitStatementId::new(self.inputs.source_unit, statement);
        let plan = self.sequential_plan_for_selected_or_ordinary(statement_id, span)?;
        let descriptor = plan.descriptor();
        let is_range_view = descriptor.provider() == IterationProvider::RangeView;
        let container_ty = self.c(descriptor.source_type());
        let element_ty = self.c(descriptor.element_type());
        let container = self.ssa_type(container_ty, span)?;
        let elem_ssa_ty = self.ssa_type(element_ty, span)?;
        let int_unit = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::Int)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let bool_unit = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::Boolean)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let int_ty = self.ssa_type(int_unit, span)?;
        let bool_ty = self.ssa_type(bool_unit, span)?;
        let mut field_parent = None;
        let source_loan = if is_range_view {
            let Some(loan) = self.range_iteration_loan(&plan, source, container, span)? else {
                return Ok(Lowered::Diverged);
            };
            loan
        } else if matches!(plan.source(), Some(UnitLoanTarget::Place(place)) if !place.is_root())
            && self.inputs.is_field_projection(source)
        {
            let Some((loan, created, _)) =
                self.borrowed_string_field_loan(source, container_ty, span)?
            else {
                return Err(error(LoweringErrorKind::MissingFact, span));
            };
            field_parent = match created.as_slice() {
                [field] if *field == loan => None,
                [owner, field] if *field == loan => Some(*owner),
                _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
            };
            loan
        } else {
            match plan.source_access() {
                UnitIterationSourceAccess::Shared => {
                    // 判空后的可空形参以视图为来源；调用方的借用指向整个可空包装。
                    let caller_loan = match self.narrowed_view(source)? {
                        Some(view) => view,
                        None => {
                            let symbol = self.named_container_symbol(source, span)?;
                            *self
                                .borrowed
                                .get(&symbol)
                                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
                        }
                    };
                    self.value(
                        ROp::SharedReborrow {
                            source: caller_loan,
                        },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target: container,
                        },
                        span,
                    )?
                }
                UnitIterationSourceAccess::Owned => {
                    if let Some(view) = self.narrowed_view(source)? {
                        self.value(
                            ROp::SharedReborrow { source: view },
                            EntityType::Loan {
                                kind: LoanKind::Shared,
                                target: container,
                            },
                            span,
                        )?
                    } else {
                        let symbol = self.named_container_symbol(source, span)?;
                        let owner = *self
                            .bindings
                            .get(&symbol)
                            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                        let place = self.value(
                            ROp::RootPlace { owner },
                            EntityType::Place(container),
                            span,
                        )?;
                        self.value(
                            ROp::BorrowBegin {
                                place,
                                kind: LoanKind::Shared,
                            },
                            EntityType::Loan {
                                kind: LoanKind::Shared,
                                target: container,
                            },
                            span,
                        )?
                    }
                }
                UnitIterationSourceAccess::Temporary => {
                    let Some(owner) =
                        self.temporary_iteration_owner(source, plan.source(), span)?
                    else {
                        return Ok(Lowered::Diverged);
                    };
                    let place =
                        self.value(ROp::RootPlace { owner }, EntityType::Place(container), span)?;
                    self.value(
                        ROp::BorrowBegin {
                            place,
                            kind: LoanKind::Shared,
                        },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target: container,
                        },
                        span,
                    )?
                }
                _ => return Err(error(LoweringErrorKind::UnsupportedNode, span)),
            }
        };
        let source_view = match plan.source_access() {
            UnitIterationSourceAccess::Shared | UnitIterationSourceAccess::Owned
                if !is_range_view =>
            {
                self.narrowed_view(source)?
            }
            _ => None,
        };
        self.end_reassigned_loop_views(span)?;
        let length_op = if is_range_view {
            ROp::RangeLength { view: source_loan }
        } else {
            ROp::ContainerLength { owner: source_loan }
        };
        let length = self.value(length_op, EntityType::Value(int_ty), span)?;
        let cursor = self.value(
            ROp::Constant(ScalarConstant::Integer(0)),
            EntityType::Value(int_ty),
            span,
        )?;
        let step = self.value(
            ROp::Constant(ScalarConstant::Integer(1)),
            EntityType::Value(int_ty),
            span,
        )?;
        let seed = FirstDelivery::new(source_loan, cursor, length, step, elem_ssa_ty, bool_unit);
        if self.try_selected_owned_loop_first_delivery(&plan, loop_body, seed, span)? {
            return Ok(Lowered::Unit);
        }
        let header = self.body.block();
        let body_block = self.body.block();
        let exhausted = self.body.block();
        let exit = self.body.block();
        self.goto(header, span)?;
        let mark = self.enter(header);
        self.leave_unclaimed(mark, span)?;
        let cond = self.value(
            ROp::Compare {
                operator: ComparisonOperator::LessThan,
                left: cursor,
                right: length,
            },
            EntityType::Value(bool_ty),
            span,
        )?;
        self.terminate(
            RTerm::Branch {
                condition: cond,
                when_true: body_block,
                when_false: exhausted,
            },
            span,
        )?;

        let mark = self.enter(body_block);
        let elem_loan = self.deliver_shared_sequential_element(
            source_loan,
            cursor,
            elem_ssa_ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: elem_ssa_ty,
            },
            is_range_view,
            span,
        )?;
        match descriptor.binding() {
            UnitSequentialIterationBinding::Discard => {}
            UnitSequentialIterationBinding::Name(binding) => {
                self.borrowed.insert(*binding, elem_loan);
            }
            UnitSequentialIterationBinding::Destructure(parts) => {
                for part in parts {
                    let Some(binding) = part.symbol() else {
                        continue;
                    };
                    let part_ssa = self.ssa_type(self.c(part.ty()), span)?;
                    let field = *self
                        .types
                        .field_indices
                        .get(&(element_ty, part.field()))
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                    let field_loan = self.value(
                        ROp::SharedFieldLoan {
                            base: elem_loan,
                            field,
                        },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target: part_ssa,
                        },
                        span,
                    )?;
                    self.borrowed.insert(binding, field_loan);
                }
            }
        }
        self.loops.push(LoopFrame {
            statement: statement_id,
            continue_target: header,
            exit,
            loans: self.pending_call_loans.len(),
            index_loans: self.index_receiver_loans.len(),
            broken: false,
            seq_for: Some(SeqForFrame {
                source_loan,
                field_parent,
                source_view,
                elem_loan,
                cursor,
                step,
                int_ty,
                range_source: is_range_view.then_some(source),
            }),
            map_for: None,
        });
        if self.try_lower_mixed_break(descriptor, loop_body, exhausted, span)? {
            return Ok(Lowered::Unit);
        }
        if self.lower_rotating_outer(statement_id, loop_body, span)? {
            return Ok(Lowered::Unit);
        }
        if self.lower_prior_current(statement_id, loop_body, span)? {
            return Ok(Lowered::Unit);
        }
        if self.lower_owned_nested_loop(statement_id, source_loan, loop_body, span)? {
            return Ok(Lowered::Unit);
        }
        if self.lower_nested_borrowed_rebind(
            statement_id,
            source_loan,
            elem_loan,
            loop_body,
            span,
        )? {
            return Ok(Lowered::Unit);
        }
        let guarded = self
            .inputs
            .guarded_captures
            .and_then(|plans| plans.get(&statement_id))
            .cloned();
        let exhausted_temporaries = self.temporaries.clone();
        let outer_views = self.active_views[..mark].to_vec();
        let reached = if let Some((owner, call_span)) = retained {
            self.retained_provider_body(owner, call_span, loop_body, guarded.is_some(), span)?
        } else if let Some(guarded) = guarded {
            self.guarded_capture_loop_body(&guarded, loop_body)? != Lowered::Diverged
        } else {
            self.statement(loop_body)? != Lowered::Diverged
        };
        self.leave(mark, span)?;
        if reached {
            self.emit_active_loop_fallthrough_backedge(span)?;
        }

        self.temporaries = exhausted_temporaries;
        self.active_views = outer_views;
        let mark = self.enter(exhausted);
        self.leave_unclaimed(mark, span)?;
        self.drops(UnitDropPoint::LoopExit(statement_id))?;
        self.goto(exit, span)?;
        self.loops.pop();

        let mark = self.enter(exit);
        self.leave_unclaimed(mark, span)?;
        Ok(Lowered::Unit)
    }

    fn map_for(
        &mut self,
        statement: StatementId,
        source: ExpressionId,
        loop_body: StatementId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let statement_id = UnitStatementId::new(self.inputs.source_unit, statement);
        let plan = self
            .inputs
            .owned
            .map_iteration(statement_id)
            .cloned()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let descriptor = plan.descriptor();
        let container_ty = self.c(descriptor.source_type());
        let key_ty = self.c(descriptor.key_type());
        let value_ty = self.c(descriptor.value_type());
        let container = self.ssa_type(container_ty, span)?;
        let key_ssa = self.ssa_type(key_ty, span)?;
        let value_ssa = self.ssa_type(value_ty, span)?;
        let ulong_unit = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::ULong)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let bool_unit = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::Boolean)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let cursor_ty = self.ssa_type(ulong_unit, span)?;
        let bool_ty = self.ssa_type(bool_unit, span)?;
        let source_view = match plan.source_access() {
            UnitIterationSourceAccess::Shared | UnitIterationSourceAccess::Owned => {
                self.narrowed_view(source)?
            }
            _ => None,
        };
        let (seed, source_loan) = match plan.source_access() {
            UnitIterationSourceAccess::Shared => {
                let caller_loan = match source_view {
                    Some(view) => view,
                    None => {
                        let symbol = self.named_container_symbol(source, span)?;
                        *self
                            .borrowed
                            .get(&symbol)
                            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
                    }
                };
                let loan = self.value(
                    ROp::SharedReborrow {
                        source: caller_loan,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: container,
                    },
                    span,
                )?;
                (caller_loan, loan)
            }
            UnitIterationSourceAccess::Owned => {
                let symbol = self.named_container_symbol(source, span)?;
                let owner = *self
                    .bindings
                    .get(&symbol)
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                if let Some(view) = source_view {
                    let loan = self.value(
                        ROp::SharedReborrow { source: view },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target: container,
                        },
                        span,
                    )?;
                    (owner, loan)
                } else {
                    let place =
                        self.value(ROp::RootPlace { owner }, EntityType::Place(container), span)?;
                    let loan = self.value(
                        ROp::BorrowBegin {
                            place,
                            kind: LoanKind::Shared,
                        },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target: container,
                        },
                        span,
                    )?;
                    (owner, loan)
                }
            }
            UnitIterationSourceAccess::Temporary => {
                let Some(owner) = self.temporary_iteration_owner(source, plan.source(), span)?
                else {
                    return Ok(Lowered::Diverged);
                };
                let place =
                    self.value(ROp::RootPlace { owner }, EntityType::Place(container), span)?;
                let loan = self.value(
                    ROp::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: container,
                    },
                    span,
                )?;
                (owner, loan)
            }
            _ => return Err(error(LoweringErrorKind::UnsupportedNode, span)),
        };
        self.end_reassigned_loop_views(span)?;
        let cursor = self.value(
            ROp::MapIterationFirst {
                source: source_loan,
            },
            EntityType::Value(cursor_ty),
            span,
        )?;
        let header = self.body.block();
        let body_block = self.body.block();
        let exhausted = self.body.block();
        let exit = self.body.block();
        self.body.blocks[header.0].preserve_header = true;
        for block in [header, body_block, exhausted] {
            self.body.blocks[block.0].origin = Some(span);
            self.body.blocks[block.0].pinned = vec![seed, source_loan, cursor];
        }
        self.body.blocks[exit.0].origin = Some(span);
        self.goto(header, span)?;
        let mark = self.enter(header);
        self.leave_unclaimed(mark, span)?;
        let cond = self.value(
            ROp::MapIterationHasNext {
                source: source_loan,
                cursor,
            },
            EntityType::Value(bool_ty),
            span,
        )?;
        self.terminate(
            RTerm::Branch {
                condition: cond,
                when_true: body_block,
                when_false: exhausted,
            },
            span,
        )?;

        let mark = self.enter(body_block);
        let key_loan = self.value(
            ROp::MapIterationKeyLoan {
                source: source_loan,
                cursor,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: key_ssa,
            },
            span,
        )?;
        let value_loan = self.value(
            ROp::MapIterationValueLoan {
                source: source_loan,
                cursor,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: value_ssa,
            },
            span,
        )?;
        self.borrowed.insert(descriptor.key_binding(), key_loan);
        self.borrowed.insert(descriptor.value_binding(), value_loan);
        self.loops.push(LoopFrame {
            statement: statement_id,
            continue_target: header,
            exit,
            loans: self.pending_call_loans.len(),
            index_loans: self.index_receiver_loans.len(),
            broken: false,
            seq_for: None,
            map_for: Some(MapForFrame {
                source_loan,
                source_view,
                key_binding: descriptor.key_binding(),
                value_binding: descriptor.value_binding(),
                key_loan,
                value_loan,
                cursor,
                cursor_ty,
            }),
        });
        let exhausted_temporaries = self.temporaries.clone();
        let outer_views = self.active_views[..mark].to_vec();
        let reached = self.statement(loop_body)? != Lowered::Diverged;
        self.leave(mark, span)?;
        if reached {
            self.emit_active_loop_fallthrough_backedge(span)?;
        }

        self.temporaries = exhausted_temporaries;
        self.active_views = outer_views;
        let mark = self.enter(exhausted);
        self.leave_unclaimed(mark, span)?;
        self.drops(UnitDropPoint::LoopExit(statement_id))?;
        self.goto(exit, span)?;
        self.loops.pop();

        let mark = self.enter(exit);
        self.leave_unclaimed(mark, span)?;
        Ok(Lowered::Unit)
    }

    pub(super) fn iteration_cleanup(
        &mut self,
        point: UnitDropPoint,
    ) -> Result<bool, LoweringError> {
        let actions = match self.mixed_break_cleanup(point)? {
            Some(actions) => actions,
            None => self.inputs.owned.iteration_cleanup_at(point),
        };
        let Some(actions) = actions.map(<[_]>::to_vec) else {
            return Ok(false);
        };
        self.emit_iteration_cleanup_actions(point, actions)?;
        Ok(true)
    }

    pub(super) fn emit_iteration_cleanup_actions(
        &mut self,
        point: UnitDropPoint,
        actions: Vec<Action>,
    ) -> Result<(), LoweringError> {
        let is_control_transfer = matches!(point, UnitDropPoint::ControlTransfer(_));
        for action in actions {
            match action {
                Action::Drop(fact) => {
                    let index = self.inputs.exact_drop_ordinal(&fact).ok_or_else(|| {
                        error(LoweringErrorKind::MissingFact, fact.value_origin())
                    })?;
                    if self.guarded_flat_drop(point, fact.target())
                        && self.consumed_drops.contains(&index)
                    {
                        continue;
                    }
                    let item = [(index, fact.target(), fact.value_origin())];
                    self.emit_drops(&item)?;
                    if is_control_transfer {
                        self.consumed_drops.insert(index);
                    } else {
                        self.finish_drops(&item);
                    }
                }
                Action::DropConditionalReceiver(fact) => {
                    if self.inputs.receiver.is_some_and(|r| {
                        r.owner == fact.owner()
                            && r.mode == lang_frontend::type_checking::ParameterMode::Value
                            && self.move_only(r.ty)
                    }) {
                        let item = [(
                            usize::MAX,
                            UnitDropTarget::This(fact.owner()),
                            fact.value_origin(),
                        )];
                        self.emit_drops(&item)?;
                    }
                }
                Action::EndBinding { statement, symbol } => {
                    let span = self.statement_span(statement.statement())?;
                    // 早退留下的非空视图借自这个绑定，须先归还。
                    self.end_views_of(symbol, span)?;
                    if let Some(seq) = self.seq_for_frame(statement) {
                        let loan = *self
                            .borrowed
                            .get(&symbol)
                            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                        if loan != seq.elem_loan {
                            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
                        }
                    } else if let Some(map_for) = self.map_for_frame(statement) {
                        let loan = if symbol == map_for.key_binding {
                            map_for.key_loan
                        } else if symbol == map_for.value_binding {
                            map_for.value_loan
                        } else {
                            return Err(error(LoweringErrorKind::MissingFact, span));
                        };
                        self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
                    }
                }
                Action::EndElement(statement) => {
                    let span = self.statement_span(statement.statement())?;
                    if let Some(seq) = self.seq_for_frame(statement) {
                        self.push(
                            ROp::BorrowEnd {
                                loan: seq.elem_loan,
                            },
                            Vec::new(),
                            span,
                        )?;
                    }
                }
                Action::FinishProvider(_)
                | Action::EndCallLoan(_)
                | Action::EndReceiverLoan(_)
                | Action::EndCaptureLoan { .. } => {}
                Action::EndSource(statement) => {
                    let span = self.statement_span(statement.statement())?;
                    if let Some(seq) = self.seq_for_frame(statement) {
                        self.push(
                            ROp::BorrowEnd {
                                loan: seq.source_loan,
                            },
                            Vec::new(),
                            span,
                        )?;
                        if let Some(loan) = seq.field_parent {
                            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
                        }
                        if let Some(range_source) = seq.range_source {
                            let actual = self.ungrouped_expr(range_source)?;
                            if self.short_ranges.contains_key(&self.unit(actual)) {
                                self.finish_short_range(range_source, span)?;
                            }
                        }
                    } else if let Some(map_for) = self.map_for_frame(statement) {
                        self.push(
                            ROp::BorrowEnd {
                                loan: map_for.source_loan,
                            },
                            Vec::new(),
                            span,
                        )?;
                    } else {
                        return Err(error(LoweringErrorKind::MissingFact, span));
                    }
                }
            }
        }
        Ok(())
    }
}
