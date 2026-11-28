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
        if facts.is_empty() {
            return None;
        }
        let initializer = self.unit(initializer);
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
            self.child_initializer(symbol, initializer, fact.parent(), span)?;
            let Some((loan, created)) = self.lower_result_place(initializer, span)? else {
                return Ok(Lowered::Diverged);
            };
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
        #[cfg(feature = "d10-catalog-experiment")]
        self.entry_commit(symbol);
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
        self.end_result_bindings(point)?;
        self.end_all_views(span)?;
        self.drops_after_result_bindings(point)
    }

    pub(super) fn end_result_bindings(
        &mut self,
        point: UnitDropPoint,
    ) -> Result<(), LoweringError> {
        let facts = self.inputs.owned.borrow_results().ends();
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
            #[cfg(feature = "d10-catalog-experiment")]
            self.entry_retire(fact.binding(), point, loan, transfer);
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
            self.end_views_of(fact.binding(), span)?;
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
            #[cfg(feature = "d10-catalog-experiment")]
            self.entry_sources_retired(fact.binding(), sources.as_deref(), transfer);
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

    pub(super) fn statement(&mut self, statement: StatementId) -> Result<Lowered, LoweringError> {
        let id = UnitStatementId::new(self.inputs.source_unit, statement);
        self.child_entry(id)?;
        if self.body.binding_plans.has_entry(id) {
            self.binding_quiescent(self.inputs.span)?;
            if !self.dead.is_empty()
                || self.this_dead
                || self.bindings.values().any(|slot| {
                    let Some(EntityType::Value(ty)) = self.body.slots.get(slot.0) else {
                        return true;
                    };
                    self.types.ssa_types.get(ty.index())
                        != Some(&crate::ssa::model::SsaTypeKind::StringOwner)
                })
            {
                return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
            }
            let block = self.current(self.inputs.span)?;
            self.body
                .binding_plans
                .enter(id, &self.bindings, block, self.inputs.span)?;
        }
        if self.body.aux_binding_plans.has_entry(id) {
            self.binding_quiescent(self.inputs.span)?;
            if !self.dead.is_empty()
                || self.this_dead
                || self.bindings.values().any(|slot| {
                    let Some(EntityType::Value(ty)) = self.body.slots.get(slot.0) else {
                        return true;
                    };
                    self.types.ssa_types.get(ty.index())
                        != Some(&crate::ssa::model::SsaTypeKind::StringOwner)
                })
            {
                return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
            }
            let block = self.current(self.inputs.span)?;
            self.body
                .aux_binding_plans
                .enter(id, &self.bindings, block, self.inputs.span)?;
        }
        if self.body.distinct_aux_plans.has_entry(id) {
            self.binding_quiescent(self.inputs.span)?;
            if !self.dead.is_empty()
                || self.this_dead
                || self.bindings.values().any(|slot| {
                    let Some(EntityType::Value(ty)) = self.body.slots.get(slot.0) else {
                        return true;
                    };
                    self.types.ssa_types.get(ty.index())
                        != Some(&crate::ssa::model::SsaTypeKind::StringOwner)
                })
            {
                return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
            }
            let block = self.current(self.inputs.span)?;
            self.body
                .distinct_aux_plans
                .enter(id, &self.bindings, block, self.inputs.span)?;
        }
        if self.body.later_aux_plans.has_entry(id) {
            self.binding_quiescent(self.inputs.span)?;
            if !self.dead.is_empty()
                || self.this_dead
                || self.bindings.values().any(|slot| {
                    let Some(EntityType::Value(ty)) = self.body.slots.get(slot.0) else {
                        return true;
                    };
                    self.types.ssa_types.get(ty.index())
                        != Some(&crate::ssa::model::SsaTypeKind::StringOwner)
                })
            {
                return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
            }
            let block = self.current(self.inputs.span)?;
            self.body
                .later_aux_plans
                .enter(id, &self.bindings, block, self.inputs.span)?;
        }
        if self.body.auxiliary_sequence_plans.has_entry(id) {
            self.binding_quiescent(self.inputs.span)?;
            if !self.dead.is_empty()
                || self.this_dead
                || self.bindings.values().any(|slot| {
                    let Some(EntityType::Value(ty)) = self.body.slots.get(slot.0) else {
                        return true;
                    };
                    self.types.ssa_types.get(ty.index())
                        != Some(&crate::ssa::model::SsaTypeKind::StringOwner)
                })
            {
                return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
            }
            let block = self.current(self.inputs.span)?;
            self.body.auxiliary_sequence_plans.enter(
                id,
                &self.bindings,
                block,
                self.inputs.span,
            )?;
        }
        if self.body.interleaved_aux_plans.has_entry(id) {
            self.binding_quiescent(self.inputs.span)?;
            if !self.dead.is_empty()
                || self.this_dead
                || self.bindings.values().any(|slot| {
                    let Some(EntityType::Value(ty)) = self.body.slots.get(slot.0) else {
                        return true;
                    };
                    self.types.ssa_types.get(ty.index())
                        != Some(&crate::ssa::model::SsaTypeKind::StringOwner)
                })
            {
                return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
            }
            let block = self.current(self.inputs.span)?;
            self.body
                .interleaved_aux_plans
                .enter(id, &self.bindings, block, self.inputs.span)?;
        }
        if self.body.multi_binding_plans.has_entry(id) {
            self.binding_quiescent(self.inputs.span)?;
            if !self.dead.is_empty()
                || self.this_dead
                || self.bindings.values().any(|slot| {
                    let Some(EntityType::Value(ty)) = self.body.slots.get(slot.0) else {
                        return true;
                    };
                    self.types.ssa_types.get(ty.index())
                        != Some(&crate::ssa::model::SsaTypeKind::StringOwner)
                })
            {
                return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
            }
            let block = self.current(self.inputs.span)?;
            self.body
                .multi_binding_plans
                .enter(id, &self.bindings, block, self.inputs.span)?;
        }
        let result = self.statement_inner(statement)?;
        let point = UnitDropPoint::AfterStatement(id);
        if result != Lowered::Diverged {
            self.drops(point)?;
        } else {
            self.unreachable_drop_points.push(point);
        }
        if self.body.binding_plans.has_completion(id) {
            self.binding_quiescent(self.inputs.span)?;
            if result == Lowered::Diverged {
                return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
            }
            let block = self.current(self.inputs.span)?;
            self.body.binding_plans.complete(
                id,
                &self.bindings,
                &self.dead,
                &self.consumed_drops,
                block,
                self.inputs.span,
            )?;
        }
        if self.body.aux_binding_plans.has_completion(id) {
            self.binding_quiescent(self.inputs.span)?;
            if result == Lowered::Diverged {
                return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
            }
            let block = self.current(self.inputs.span)?;
            self.body.aux_binding_plans.complete(
                id,
                &self.bindings,
                &self.dead,
                &self.consumed_drops,
                block,
                self.inputs.span,
            )?;
        }
        if self.body.distinct_aux_plans.has_completion(id) {
            self.binding_quiescent(self.inputs.span)?;
            if result == Lowered::Diverged {
                return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
            }
            let block = self.current(self.inputs.span)?;
            self.body.distinct_aux_plans.complete(
                id,
                &self.bindings,
                &self.dead,
                &self.consumed_drops,
                block,
                self.inputs.span,
            )?;
        }
        if self.body.later_aux_plans.has_completion(id) {
            self.binding_quiescent(self.inputs.span)?;
            if result == Lowered::Diverged {
                return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
            }
            let block = self.current(self.inputs.span)?;
            self.body.later_aux_plans.complete(
                id,
                &self.bindings,
                &self.dead,
                &self.consumed_drops,
                block,
                self.inputs.span,
            )?;
        }
        if self.body.auxiliary_sequence_plans.has_completion(id) {
            self.binding_quiescent(self.inputs.span)?;
            if result == Lowered::Diverged {
                return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
            }
            let block = self.current(self.inputs.span)?;
            self.body.auxiliary_sequence_plans.complete(
                id,
                &self.bindings,
                &self.dead,
                &self.consumed_drops,
                block,
                self.inputs.span,
            )?;
        }
        if self.body.interleaved_aux_plans.has_completion(id) {
            self.binding_quiescent(self.inputs.span)?;
            if result == Lowered::Diverged {
                return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
            }
            let block = self.current(self.inputs.span)?;
            self.body.interleaved_aux_plans.complete(
                id,
                &self.bindings,
                &self.dead,
                &self.consumed_drops,
                block,
                self.inputs.span,
            )?;
        }
        if self.body.multi_binding_plans.has_completion(id) {
            self.binding_quiescent(self.inputs.span)?;
            if result == Lowered::Diverged {
                return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
            }
            let block = self.current(self.inputs.span)?;
            self.body.multi_binding_plans.complete(
                id,
                &self.bindings,
                &self.dead,
                &self.consumed_drops,
                block,
                self.inputs.span,
            )?;
        }
        self.child_completion(id, result)?;
        self.fresh_source_completion(id, result)?;
        Ok(result)
    }
    pub(super) fn binding_quiescent(&self, span: Span) -> Result<(), LoweringError> {
        if !self.borrowed.is_empty()
            || !self.result_source_loans.is_empty()
            || !self.pending_call_loans.is_empty()
            || !self.range_views.is_empty()
            || !self.short_ranges.is_empty()
            || !self.capture_loans.is_empty()
            || !self.pending_views.is_empty()
            || !self.active_views.is_empty()
            || !self.loops.is_empty()
            || !self.temporaries.is_empty()
            || self
                .block
                .and_then(|block| self.narrowed.get(&block))
                .is_some_and(|entries| !entries.is_empty())
            || self.receiver.is_some()
        {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        Ok(())
    }
}
