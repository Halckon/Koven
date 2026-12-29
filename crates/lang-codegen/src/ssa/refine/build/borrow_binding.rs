//! Local borrow binding initialization, statement loan-tag dispatch, and receipt retirement.
use super::*;
use crate::ssa::{
    borrow_result_support::ordinary_local,
    model::LoanKind,
    refine::body::{LoanTag, RStmt},
};
use lang_frontend::ownership_checking::BorrowBindingStorage;

impl Builder<'_, '_> {
    pub(super) fn push(
        &mut self,
        op: ROp,
        results: Vec<Slot>,
        span: Span,
    ) -> Result<(), LoweringError> {
        self.sync_dead();
        let block = self.current(span)?;
        let consumer = self.body.loan_plans.statement(&op, &results, block, span)?;
        let receiver = self
            .body
            .receiver_plans
            .statement(&op, &results, block, span)?;
        let named = self
            .body
            .named_plans
            .statement(&op, &results, block, span)?;
        let temporary = self
            .body
            .temporary_plans
            .statement(&op, &results, block, span)?;
        let binding = self
            .body
            .binding_plans
            .statement(&op, &results, block, span)?;
        let child = self
            .body
            .child_plans
            .statement(&op, &results, block, span)?;
        let loan_tag = match (consumer, receiver, named, temporary, binding, child) {
            (Some(tag), None, None, None, None, None) => Some(LoanTag::Consumer(tag)),
            (None, Some(tag), None, None, None, None) => Some(LoanTag::Receiver(tag)),
            (None, None, Some(tag), None, None, None) => Some(LoanTag::Named(tag)),
            (None, None, None, Some(tag), None, None) => Some(LoanTag::Temporary(tag)),
            (None, None, None, None, Some(tag), None) => Some(LoanTag::Binding(tag)),
            (None, None, None, None, None, Some(tag)) => Some(LoanTag::Child(tag)),
            (None, None, None, None, None, None) => None,
            _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
        };
        let forward = self
            .body
            .forward_plans
            .statement(&op, &results, block, span)?;
        let loan_tag = match (loan_tag, forward) {
            (None, Some(tag)) => Some(LoanTag::Forward(tag)),
            (tag, None) => tag,
            _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
        };
        let branch = self
            .body
            .branch_plans
            .statement(&op, &results, block, span)?;
        let loan_tag = match (loan_tag, branch) {
            (None, Some(tag)) => Some(LoanTag::Branch(tag)),
            (tag, None) => tag,
            _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
        };
        let nested = self
            .body
            .nested_plans
            .statement(&op, &results, block, span)?;
        let loan_tag = match (loan_tag, nested) {
            (None, Some(tag)) => Some(LoanTag::Nested(tag)),
            (tag, None) => tag,
            _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
        };
        let bounded = self
            .body
            .bounded_plans
            .statement(&op, &results, block, span)?;
        let loan_tag = match (loan_tag, bounded) {
            (None, Some(tag)) => Some(LoanTag::Bounded(tag)),
            (tag, None) => tag,
            _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
        };
        let single = self
            .body
            .single_plans
            .statement(&op, &results, block, span)?;
        let loan_tag = match (loan_tag, single) {
            (None, Some(tag)) => Some(LoanTag::Single(tag)),
            (tag, None) => tag,
            _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
        };
        let multi = self
            .body
            .multi_plans
            .statement(&op, &results, block, span)?;
        let loan_tag = match (loan_tag, multi) {
            (None, Some(tag)) => Some(LoanTag::Multi(tag)),
            (tag, None) => tag,
            _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
        };
        let auxiliary = self
            .body
            .aux_binding_plans
            .statement(&op, &results, block, span)?;
        let loan_tag = match (loan_tag, auxiliary) {
            (None, Some(tag)) => Some(LoanTag::AuxBinding(tag)),
            (tag, None) => tag,
            _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
        };
        let distinct_aux = self
            .body
            .distinct_aux_plans
            .statement(&op, &results, block, span)?;
        let loan_tag = match (loan_tag, distinct_aux) {
            (None, Some(tag)) => Some(LoanTag::DistinctAux(tag)),
            (tag, None) => tag,
            _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
        };
        let later_aux = self
            .body
            .later_aux_plans
            .statement(&op, &results, block, span)?;
        let loan_tag = match (loan_tag, later_aux) {
            (None, Some(tag)) => Some(LoanTag::LaterAux(tag)),
            (tag, None) => tag,
            _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
        };
        let auxiliary_sequence = self
            .body
            .auxiliary_sequence_plans
            .statement(&op, &results, block, span)?;
        let loan_tag = match (loan_tag, auxiliary_sequence) {
            (None, Some(tag)) => Some(LoanTag::AuxiliarySequence(tag)),
            (tag, None) => tag,
            _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
        };
        let interleaved_aux = self
            .body
            .interleaved_aux_plans
            .statement(&op, &results, block, span)?;
        let loan_tag = match (loan_tag, interleaved_aux) {
            (None, Some(tag)) => Some(LoanTag::InterleavedAux(tag)),
            (tag, None) => tag,
            _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
        };
        let multi_binding = self
            .body
            .multi_binding_plans
            .statement(&op, &results, block, span)?;
        let loan_tag = match (loan_tag, multi_binding) {
            (None, Some(tag)) => Some(LoanTag::MultiBinding(tag)),
            (tag, None) => tag,
            _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
        };
        let loop_tag = self.body.loop_plans.statement(&op, &results, block, span)?;
        let fresh_loop_tag = self
            .body
            .fresh_loop_plans
            .statement(&op, &results, block, span)?;
        self.body.blocks[block.0].statements.push(RStmt {
            loop_tag,
            fresh_loop_tag,
            op,
            results,
            span,
            loan_tag,
        });
        Ok(())
    }

    /// Appends `op` producing one fresh slot of `ty`.
    pub(super) fn value(
        &mut self,
        op: ROp,
        ty: EntityType,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let slot = self.body.slot(ty);
        self.push(op, vec![slot], span)?;
        Ok(slot)
    }

    pub(super) fn finish_loan_receipts(&self) -> Result<(), LoweringError> {
        self.body
            .aux_binding_plans
            .finish(&self.consumed_drops, self.inputs.span)?;
        self.body
            .distinct_aux_plans
            .finish(&self.consumed_drops, self.inputs.span)?;
        self.body
            .later_aux_plans
            .finish(&self.consumed_drops, self.inputs.span)?;
        self.body
            .auxiliary_sequence_plans
            .finish(&self.consumed_drops, self.inputs.span)?;
        self.body
            .interleaved_aux_plans
            .finish(&self.consumed_drops, self.inputs.span)?;
        self.body
            .multi_binding_plans
            .finish(&self.consumed_drops, self.inputs.span)?;
        self.body.forward_plans.finish(self.inputs.span)?;
        self.body.branch_plans.finish(self.inputs.span)?;
        self.body.nested_plans.finish(self.inputs.span)?;
        self.body.bounded_plans.finish(self.inputs.span)?;
        self.body.loop_plans.finish(self.inputs.span)?;
        self.body.fresh_loop_plans.finish(self.inputs.span)?;
        self.body.single_plans.finish(self.inputs.span)?;
        self.body.multi_plans.finish(self.inputs.span)?;
        self.body
            .loan_plans
            .finish(&self.consumed_drops, self.inputs.span)?;
        self.body
            .receiver_plans
            .finish(&self.consumed_drops, self.inputs.span)?;
        self.body
            .named_plans
            .finish(&self.consumed_drops, self.inputs.span)?;
        self.body
            .temporary_plans
            .finish(&self.consumed_drops, self.inputs.span)?;
        self.body
            .binding_plans
            .finish(&self.consumed_drops, self.inputs.span)?;
        self.body
            .child_plans
            .finish(&self.consumed_drops, self.inputs.span)
    }

    pub(super) fn authorize_loan_drops(
        &mut self,
        index: usize,
        target: UnitDropTarget,
        slot: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        self.body
            .aux_binding_plans
            .drop_fact(index, target, slot, span)?;
        self.body
            .distinct_aux_plans
            .drop_fact(index, target, slot, span)?;
        self.body
            .later_aux_plans
            .drop_fact(index, target, slot, span)?;
        self.body
            .auxiliary_sequence_plans
            .drop_fact(index, target, slot, span)?;
        self.body
            .interleaved_aux_plans
            .drop_fact(index, target, slot, span)?;
        self.body
            .multi_binding_plans
            .drop_fact(index, target, slot, span)?;
        self.body.loan_plans.drop_fact(index, target, slot, span)?;
        self.body
            .receiver_plans
            .drop_fact(index, target, slot, span)?;
        self.body.named_plans.drop_fact(index, target, slot, span)?;
        self.body
            .temporary_plans
            .drop_fact(index, target, slot, span)?;
        self.body
            .binding_plans
            .drop_fact(index, target, slot, span)?;
        self.body.child_plans.drop_fact(index, target, slot, span)
    }

    pub(super) fn borrow_binding_initializer(
        &self,
        initializer: ExpressionId,
        binding: Option<UnitSymbolId>,
    ) -> Option<&crate::ssa::refine::drop_index::BindingFact> {
        let facts = self.inputs.owned.borrow_results().bindings();
        let initializer = self.unit(initializer);
        if facts.is_empty() {
            if let Some(prepared) = self.inputs.exact_indexed_borrow_caller() {
                let fact = prepared.caller_binding();
                return (fact.initializer() == initializer
                    && binding.is_none_or(|symbol| fact.binding() == symbol))
                .then_some(fact);
            }
            return None;
        }
        #[cfg(test)]
        crate::ssa::refine::receiver_receipt::work_count::visit(|c| {
            c.binding_initializer_queries += 1
        });
        if let Some(index) = self.inputs.drop_index {
            return index.binding_initializer(facts, initializer, binding);
        }
        facts.iter().find(|fact| {
            #[cfg(test)]
            crate::ssa::refine::receiver_receipt::work_count::visit(|c| {
                c.binding_initializer_scan_rows += 1
            });
            fact.initializer() == initializer
                && binding.is_none_or(|symbol| fact.binding() == symbol)
        })
    }

    pub(super) fn local_borrow_binding(
        &mut self,
        symbol: UnitSymbolId,
        initializer: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(initializer);
        let fact = self
            .borrow_binding_initializer(initializer, Some(symbol))
            .cloned()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let nested = self.inputs.owned.nested_range_binding(symbol).is_some();
        if nested && fact.storage() != BorrowBindingStorage::NewRangeDescriptor {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        if fact.storage() == BorrowBindingStorage::NewRangeDescriptor {
            let result = if nested {
                let sources = self
                    .inputs
                    .nested_range_sources(&fact)
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                self.lower_nested_range_binding(initializer, sources, span)?
            } else {
                self.lower_range_call(initializer, span)?
            };
            let Some((view, loan, created)) = result else {
                return Ok(Lowered::Diverged);
            };
            self.range_views.insert(symbol, view);
            self.borrowed.insert(symbol, loan);
            self.result_source_loans.insert(symbol, created);
            return Ok(Lowered::Unit);
        }
        if fact.storage() == BorrowBindingStorage::BorrowedCarrierMetadata
            && fact.source_loan().is_none()
            && let Ok(root) = self.ungrouped_expr(initializer)
            && let Ok(parent_sym) = self.reference(self.span(root))
            && let Some(&view) = self.range_views.get(&parent_sym)
        {
            if fact.parent() != Some(parent_sym) {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
            let target = self.ssa_type(self.expression_type(initializer)?, span)?;
            let place = self.value(
                ROp::RootPlace { owner: view },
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
            self.borrowed.insert(symbol, loan);
            return Ok(Lowered::Unit);
        }
        let Some(source) = fact.source_loan() else {
            if let Some(declared) = self.cursor_declaration(symbol, initializer, span)? {
                return Ok(declared);
            }
            self.child_initializer(symbol, initializer, fact.parent(), span)?;
            let Some(lowered) = self.lower_result_place(initializer, span)? else {
                return Ok(Lowered::Diverged);
            };
            let (loan, created) = self.rebase_cursor_alias(symbol, initializer, lowered, span)?;
            self.borrowed.insert(symbol, loan);
            self.result_source_loans.insert(symbol, created);
            self.body.child_plans.child_commit(
                symbol,
                &self.borrowed,
                &self.result_source_loans,
                span,
            )?;
            return Ok(Lowered::Unit);
        };
        if self.inputs.is_cursor(symbol) {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        self.note_cursor_result(symbol, source.argument().expression())?;
        self.body.binding_plans.activate(symbol, id, source, span)?;
        self.body
            .aux_binding_plans
            .activate(symbol, id, source, span)?;
        self.body
            .distinct_aux_plans
            .activate(symbol, id, source, span)?;
        self.body
            .later_aux_plans
            .activate(symbol, id, source, span)?;
        self.body
            .auxiliary_sequence_plans
            .activate(symbol, id, source, span)?;
        self.body
            .interleaved_aux_plans
            .activate(symbol, id, source, span)?;
        self.body
            .multi_binding_plans
            .activate(symbol, id, source, span)?;
        self.body.child_plans.activate(symbol, id, source, span)?;
        let local_policy = ordinary_local::policy(
            self.inputs.parsed,
            self.inputs.typed,
            self.inputs.owned,
            &fact,
        );
        let Some((loan, created)) =
            self.lower_result_call(initializer, source, span, local_policy, None, None)?
        else {
            return Ok(Lowered::Diverged);
        };
        self.borrowed.insert(symbol, loan);
        self.result_source_loans.insert(symbol, created);
        self.body
            .binding_plans
            .commit(symbol, &self.borrowed, &self.result_source_loans, span)?;
        self.body.aux_binding_plans.commit(
            symbol,
            &self.borrowed,
            &self.result_source_loans,
            span,
        )?;
        self.body.distinct_aux_plans.commit(
            symbol,
            &self.borrowed,
            &self.result_source_loans,
            span,
        )?;
        self.body.later_aux_plans.commit(
            symbol,
            &self.borrowed,
            &self.result_source_loans,
            span,
        )?;
        self.body.auxiliary_sequence_plans.commit(
            symbol,
            &self.borrowed,
            &self.result_source_loans,
            span,
        )?;
        self.body.interleaved_aux_plans.commit(
            symbol,
            &self.borrowed,
            &self.result_source_loans,
            span,
        )?;
        self.body.multi_binding_plans.commit(
            symbol,
            &self.borrowed,
            &self.result_source_loans,
            span,
        )?;
        self.body
            .child_plans
            .commit(symbol, &self.borrowed, &self.result_source_loans, span)?;
        Ok(Lowered::Unit)
    }

    pub(super) fn finish_return_drops(
        &mut self,
        point: UnitDropPoint,
        span: Span,
    ) -> Result<(), LoweringError> {
        // End pending calls and lexical child loans before their nullable views.
        self.end_pending_call_loans(span)?;
        if self.named_range_return_cleanup(point, span)? {
            return Ok(());
        }
        if self.finish_borrowed_iteration_return(point, span)? {
            return Ok(());
        }
        self.end_result_bindings(point)?;
        // `for` 的来源借用从判空视图再借出，迭代清理归还来源之后才能归还该视图。
        let sources: Vec<Slot> = self
            .loops
            .iter()
            .filter_map(|frame| {
                let sequential = frame.seq_for.and_then(|seq| seq.source_view);
                sequential.or_else(|| frame.map_for.and_then(|map| map.source_view))
            })
            .collect();
        self.end_views_except(&sources, span)?;
        if !self.maybe_finish_partial_resource(point, span)? {
            self.drops_after_result_bindings(point)?;
        }
        self.end_all_views(span)
    }

    /// End the provider before its lexical parent on a return path. Keep
    /// outer owner drops after the binding end, even for an empty drop tail.
    fn finish_borrowed_iteration_return(
        &mut self,
        point: UnitDropPoint,
        span: Span,
    ) -> Result<bool, LoweringError> {
        use lang_frontend::ownership_checking::{
            UnitIterationCleanupAction as Action, UnitLoanTarget,
        };
        if self.loops.is_empty() || self.result_source_loans.is_empty() {
            return Ok(false);
        }
        let Some(actions) = self.inputs.owned.iteration_cleanup_at(point) else {
            return Ok(false);
        };
        // Exit actions run innermost first. An alias shared by several
        // providers must outlive the last reborrow, but not its own owner.
        let mut last_use = std::collections::BTreeMap::new();
        for (index, action) in actions.iter().enumerate() {
            let Action::EndSource(statement) = action else {
                continue;
            };
            let Some(frame) = self.loops.iter().find(|f| f.statement == *statement) else {
                continue;
            };
            // 来源取自该绑定的判空视图时次序相同：先归还循环借用，再由绑定归还视图。
            let source = if frame.map_for.is_some() {
                // Map 计划记录的是绑定背后的来源，这里按源码里的名字找回绑定。
                self.iteration_source_name(*statement)?
            } else if frame.seq_for.is_some_and(|seq| seq.range_source.is_none())
                && let Some(plan) = self.inputs.ordinary_iteration(*statement)
                && let Some(UnitLoanTarget::Place(place)) = plan.source()
                && place.is_root()
            {
                Some(place.root())
            } else {
                None
            };
            if let Some(source) = source
                && self.result_source_loans.contains_key(&source)
            {
                last_use.insert(source, index + 1);
            }
        }
        let ends = self.inputs.owned.borrow_results().ends();
        if last_use.is_empty()
            || !ends
                .iter()
                .any(|e| e.point() == point && last_use.contains_key(&e.binding()))
        {
            return Ok(false);
        }
        let mut from = 0;
        for end in ends.iter().filter(|e| e.point() == point) {
            if let Some(&to) = last_use.get(&end.binding())
                && to > from
            {
                self.emit_iteration_cleanup_actions(point, actions[from..to].to_vec())?;
                from = to;
            }
            self.end_binding_rows(point, [*end])?;
        }
        self.end_all_views(span)?;
        self.emit_iteration_cleanup_actions(point, actions[from..].to_vec())?;
        Ok(true)
    }

    /// `for (… in name)` 的来源名字；其他来源返回 `None`。
    fn iteration_source_name(
        &self,
        statement: lang_frontend::type_checking::UnitStatementId,
    ) -> Result<Option<UnitSymbolId>, LoweringError> {
        let span = self.statement_span(statement.statement())?;
        let Ok(Statement::For { source, .. }) = self
            .inputs
            .parsed
            .ast()
            .statements()
            .get(statement.statement())
            .map(|node| node.payload())
        else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        match self.node(self.ungrouped_expr(*source)?)? {
            (Expression::Name, span) => self.reference(span).map(Some),
            _ => Ok(None),
        }
    }

    pub(super) fn end_result_bindings(
        &mut self,
        point: UnitDropPoint,
    ) -> Result<(), LoweringError> {
        let facts = self.inputs.owned.borrow_results().ends();
        let prepared_end = self
            .inputs
            .exact_indexed_borrow_caller()
            .map(|prepared| [prepared.caller_binding_end()]);
        let facts = prepared_end.as_ref().map_or(facts, |end| end.as_slice());
        if facts.is_empty() {
            return Ok(());
        }
        let matching = |fact: &&lang_frontend::ownership_checking::BorrowBindingEndFact<
            lang_frontend::name_resolution::UnitSymbolId,
            UnitDropPoint,
        >| {
            #[cfg(test)]
            crate::ssa::refine::receiver_receipt::work_count::visit(|c| c.binding_end_rows += 1);
            fact.point() == point
        };
        #[cfg(test)]
        crate::ssa::refine::receiver_receipt::work_count::visit(|c| {
            c.binding_end_queries += 1;
            c.binding_end_full_scan_rows += facts.len();
        });
        let ends: Vec<_> = if let Some(index) = self.inputs.drop_index {
            index
                .binding_end_rows(point, facts)
                .iter()
                .filter_map(|&row| facts.get(row))
                .filter(matching)
                .copied()
                .collect()
        } else {
            facts.iter().filter(matching).copied().collect()
        };
        self.end_binding_rows(point, ends)
    }

    fn end_binding_rows(
        &mut self,
        point: UnitDropPoint,
        ends: impl IntoIterator<
            Item = lang_frontend::ownership_checking::BorrowBindingEndFact<
                UnitSymbolId,
                UnitDropPoint,
            >,
        >,
    ) -> Result<(), LoweringError> {
        // A control transfer ends the bindings on its own path only; the fall-through path
        // still holds them (SPEC-0393).
        let transfer = matches!(point, UnitDropPoint::ControlTransfer(_));
        for fact in ends {
            if self
                .inputs
                .owned
                .nested_range_binding(fact.binding())
                .is_some_and(|receipt| receipt.end() != point || transfer)
            {
                return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
            }
            let loan = if transfer {
                self.borrowed.get(&fact.binding()).copied()
            } else {
                self.borrowed.remove(&fact.binding())
            };
            self.body.binding_plans.retire(
                fact.binding(),
                point,
                loan,
                self.result_source_loans
                    .get(&fact.binding())
                    .map(Vec::as_slice),
                self.inputs.span,
            )?;
            self.body.aux_binding_plans.retire(
                fact.binding(),
                point,
                loan,
                self.result_source_loans
                    .get(&fact.binding())
                    .map(Vec::as_slice),
                self.inputs.span,
            )?;
            self.body.distinct_aux_plans.retire(
                fact.binding(),
                point,
                loan,
                self.result_source_loans
                    .get(&fact.binding())
                    .map(Vec::as_slice),
                self.inputs.span,
            )?;
            self.body.later_aux_plans.retire(
                fact.binding(),
                point,
                loan,
                self.result_source_loans
                    .get(&fact.binding())
                    .map(Vec::as_slice),
                self.inputs.span,
            )?;
            self.body.auxiliary_sequence_plans.retire(
                fact.binding(),
                point,
                loan,
                self.result_source_loans
                    .get(&fact.binding())
                    .map(Vec::as_slice),
                self.inputs.span,
            )?;
            self.body.interleaved_aux_plans.retire(
                fact.binding(),
                point,
                loan,
                self.result_source_loans
                    .get(&fact.binding())
                    .map(Vec::as_slice),
                self.inputs.span,
            )?;
            self.body.multi_binding_plans.retire(
                fact.binding(),
                point,
                loan,
                self.result_source_loans
                    .get(&fact.binding())
                    .map(Vec::as_slice),
                self.inputs.span,
            )?;
            self.body.child_plans.retire(
                fact.binding(),
                point,
                loan,
                self.result_source_loans
                    .get(&fact.binding())
                    .map(Vec::as_slice),
                self.inputs.span,
            )?;
            let Some(loan) = loan else {
                continue;
            };
            let markers = self
                .inputs
                .owned
                .borrow_results()
                .bindings()
                .iter()
                .map(|b| (b.binding(), b.marker_span()));
            #[cfg(test)]
            crate::ssa::refine::receiver_receipt::work_count::visit(|c| {
                c.binding_marker_queries += 1
            });
            let marker = if let Some(index) = self.inputs.drop_index {
                index.binding_marker(fact.binding(), markers)
            } else {
                markers
                    .inspect(|_| {
                        #[cfg(test)]
                        crate::ssa::refine::receiver_receipt::work_count::visit(|c| {
                            c.binding_marker_scan_rows += 1
                        });
                    })
                    .find_map(|(symbol, span)| (symbol == fact.binding()).then_some(span))
            };
            let span = marker.unwrap_or(self.inputs.span);
            // The nullable proof borrows this lexical loan's slot. Keep the
            // producer alive until its active proof has been retired on this path.
            self.end_binding_views(fact.binding(), loan, span)?;
            let view = if transfer {
                self.range_views.get(&fact.binding()).copied()
            } else {
                self.range_views.remove(&fact.binding())
            };
            if let Some(view) = view {
                self.push(ROp::RangeEnd { view, source: loan }, Vec::new(), span)?;
            } else {
                self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
            }
            let sources = if transfer {
                self.result_source_loans.get(&fact.binding()).cloned()
            } else {
                self.result_source_loans.remove(&fact.binding())
            };
            if let Some(sources) = sources {
                for source in sources.into_iter().rev() {
                    self.push(ROp::BorrowEnd { loan: source }, Vec::new(), span)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn named_argument_loan(
        &mut self,
        call: UnitExpressionId,
        value_expression: ExpressionId,
        value: Slot,
        parameter_type: UnitTypeId,
        call_arg_span: Span,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        if self
            .inputs
            .owned_active_enum_root_argument(call, value_expression, parameter_type)
            .is_some()
        {
            self.ensure_named_case_when_owner(value_expression, value)?;
        }
        let value = self.adapt_borrowed(value, value_expression, parameter_type)?;
        self.body.later_aux_plans.later_operand(
            call,
            self.unit(value_expression),
            value,
            &self.bindings,
            span,
        )?;
        self.body.auxiliary_sequence_plans.sequence_operand(
            call,
            self.unit(value_expression),
            value,
            &self.bindings,
            span,
        )?;
        self.body.interleaved_aux_plans.sequence_operand(
            call,
            self.unit(value_expression),
            value,
            &self.bindings,
            (&self.borrowed, &self.result_source_loans),
            span,
        )?;
        self.body.multi_binding_plans.sequence_operand(
            call,
            self.unit(value_expression),
            value,
            &self.bindings,
            (&self.borrowed, &self.result_source_loans),
            span,
        )?;
        self.body.named_plans.enter(
            call,
            self.unit(value_expression),
            value,
            &self.bindings,
            span,
        )?;
        self.body.temporary_plans.enter(
            call,
            self.unit(value_expression),
            value,
            &self.temporaries,
            span,
        )?;
        let target = self.body.slots[value.0];
        let EntityType::Value(target) = target else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        // The loan originates at the borrowed argument; it ends at the call.
        let argument_span = self.span(value_expression);
        let place = self.value(
            ROp::RootPlace { owner: value },
            EntityType::Place(target),
            call_arg_span,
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
            argument_span,
        )?;
        Ok(loan)
    }
}

mod statement_receipts;
