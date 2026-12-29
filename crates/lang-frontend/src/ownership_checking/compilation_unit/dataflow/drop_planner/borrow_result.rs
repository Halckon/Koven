//! Borrow binding 的来源保护及显式子到父终止顺序。
use super::borrow_binding_transport::dependency_drop::Batch;
use super::*;
use crate::ownership_checking::{
    BorrowBindingEndFact, RangeUseFact, UnitDropPoint, UnitLoanTarget,
};

type UnitRangeUse = RangeUseFact<UnitExpressionId, UnitLoanTarget>;
pub(super) type RangeUseIndex<'a> = BTreeMap<UnitExpressionId, &'a UnitRangeUse>;

pub(super) fn index_range_uses(facts: &[UnitRangeUse]) -> RangeUseIndex<'_> {
    // Checker rollback is complete. Keep the prior first-match behavior without
    // scanning unrelated ranges (including on the common no-fact path).
    let mut index = BTreeMap::new();
    for fact in facts {
        index.entry(fact.expression()).or_insert(fact);
    }
    index
}

pub(super) fn index_range_upstream(facts: &[UnitRangeUse]) -> RangeUseIndex<'_> {
    let mut index = BTreeMap::new();
    for fact in facts {
        if let Some(source) = fact.upstream_source_loan() {
            index.entry(source.call()).or_insert(fact);
        }
    }
    index
}

impl DropPlanner<'_, '_> {
    pub(super) fn borrow_return_reads(&self, expression: UnitExpressionId) -> bool {
        #[cfg(test)]
        {
            let [queries, probes] = self.return_lookup_probe.get();
            self.return_lookup_probe.set([queries + 1, probes + 1]);
        }
        self.return_reads.contains(&expression)
    }

    pub(super) fn range_use(&self, expression: ExpressionId) -> Option<&UnitRangeUse> {
        self.range_use_index
            .get(&self.checker.unit_expression(expression))
            .copied()
    }

    pub(super) fn continue_borrow_call_source(
        &self,
        id: ExpressionId,
        state: &mut ValueState,
    ) -> Option<(UnitSymbolId, PlannerDropPoint)> {
        if let Some(fact) = self
            .range_upstream_index
            .get(&self.checker.unit_expression(id))
            && let UnitLoanTarget::Place(place) = fact.origin()
        {
            let consumer = match fact.site() {
                crate::ownership_checking::RangeUseSite::Call(consumer) => consumer.expression(),
                crate::ownership_checking::RangeUseSite::Iteration => {
                    fact.expression().expression()
                }
            };
            let pending = (consumer, place.root());
            if state.position(place.root()).is_some() && !state.pending_borrows.contains(&pending) {
                state.pending_borrows.push(pending);
            }
        }
        // 只读位置的借用结果：来源存活到外围运算完成，由该运算清理。
        if let Some(fact) = self
            .checker
            .borrow_results
            .reads
            .get(&self.checker.unit_expression(id))
            && let UnitLoanTarget::Place(place) = fact.origin()
            && state.position(place.root()).is_some()
        {
            state
                .pending_borrows
                .push((fact.consumer().expression(), place.root()));
        }
        let mut copied_source = None;
        for fact in self
            .checker
            .borrow_results
            .call_uses
            .iter()
            .filter(|fact| fact.expression() == self.checker.unit_expression(id))
        {
            let crate::ownership_checking::UnitLoanTarget::Place(place) = fact.origin() else {
                continue;
            };
            if fact.end_point()
                == crate::ownership_checking::UnitDropPoint::AfterExpression(fact.argument())
            {
                copied_source = Some((
                    place.root(),
                    PlannerDropPoint::AfterExpression(fact.argument().expression()),
                ));
            } else if state.position(place.root()).is_some()
                && !state
                    .pending_borrows
                    .contains(&(fact.call().expression(), place.root()))
            {
                state
                    .pending_borrows
                    .push((fact.call().expression(), place.root()));
            }
        }
        copied_source
    }

    pub(super) fn continue_range_source(&self, id: ExpressionId, state: &mut ValueState) {
        if let Some(fact) = self.range_use(id) {
            let consumer = match fact.site() {
                crate::ownership_checking::RangeUseSite::Call(outer) => outer.expression(),
                crate::ownership_checking::RangeUseSite::Iteration => id,
            };
            // Call consumers keep the root until their return. Iteration consumers
            // hand this pending protection to the provider after source evaluation.
            if let crate::ownership_checking::UnitLoanTarget::Place(place) = fact.origin()
                && state.position(place.root()).is_some()
                && !state.pending_borrows.contains(&(consumer, place.root()))
            {
                state.pending_borrows.push((consumer, place.root()));
            }
            match fact.site() {
                crate::ownership_checking::RangeUseSite::Call(outer) => {
                    for temporary in &mut state.pending_temporaries {
                        if temporary.control == id {
                            temporary.control = outer.expression();
                        }
                    }
                }
                crate::ownership_checking::RangeUseSite::Iteration => {
                    state
                        .pending_temporaries
                        .retain(|temporary| temporary.control != id);
                }
            }
        }
    }
    pub(super) fn finish_call_borrows(
        &self,
        id: ExpressionId,
        borrowed_roots: &mut Vec<UnitSymbolId>,
        state: &mut ValueState,
    ) {
        #[cfg(test)]
        super::cb_retained_map_raw::call(self, id, state, false);
        state.pending_capture_borrows.retain(|borrow| {
            if borrow.call != id {
                return true;
            }
            if !borrowed_roots.contains(&borrow.symbol) {
                borrowed_roots.push(borrow.symbol);
            }
            false
        });
        state.pending_borrows.retain(|(call, root)| {
            if *call != id {
                return true;
            }
            if !borrowed_roots.contains(root) {
                borrowed_roots.push(*root);
            }
            false
        });
    }
    pub(super) fn statement_with_borrow_ends(
        &mut self,
        id: StatementId,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        self.enter_binding_region(id, state);
        self.enter_auxiliary_binding_region(id, state);
        self.enter_child_region(id, state);
        let result = self.statement_inner(id, state);
        if matches!(result, Ok(true)) {
            let point = PlannerDropPoint::AfterStatement(id);
            let selected = self
                .checker
                .borrow_results
                .ends
                .iter()
                .filter(|fact| fact.point == point.into_unit(self.checker.source_unit))
                .map(|fact| fact.binding)
                .collect();
            self.end_selected_borrow_bindings(point, state, &selected);
        }
        self.finish_binding_region_statement(id, matches!(result, Ok(true)), state);
        self.finish_auxiliary_binding_region_statement(id, matches!(result, Ok(true)), state);
        self.finish_child_region_statement(id, matches!(result, Ok(true)), state);
        result
    }
    pub(super) fn borrow_source_protected(&self, symbol: UnitSymbolId, state: &ValueState) -> bool {
        state.borrow_bindings.iter().chain(&state.pending_borrow_results).any(|binding| self.checker.borrow_results.bindings.iter().any(|fact| fact.binding == *binding && matches!(&fact.origin, crate::ownership_checking::UnitLoanTarget::Place(place) if place.root() == symbol)))
    }
    pub(super) fn end_borrow_bindings(
        &mut self,
        point: PlannerDropPoint,
        state: &mut ValueState,
        selected: impl Fn(usize) -> bool,
    ) {
        let bindings = state
            .borrow_bindings
            .iter()
            .copied()
            .filter(|binding| {
                self.binding_depths
                    .get(binding)
                    .is_some_and(|depth| selected(*depth))
            })
            .collect();
        self.end_selected_borrow_bindings(point, state, &bindings);
    }

    fn is_local_indexed_retirement(
        &self,
        tx: &crate::ownership_checking::UnitBorrowBindingTransportFact,
        state: &ValueState,
    ) -> bool {
        let [trace] = self
            .checker
            .borrow_results
            .indexed_binding_traces
            .as_slice()
        else {
            return false;
        };
        let loan = tx.source_loan();
        let UnitLoanTarget::Place(place) = loan.target() else {
            return false;
        };
        let root = place.root();
        let valid_owner = if self
            .indexed_formal
            .is_some_and(|site| site.matches_owned_formal(root))
        {
            state.values.iter().any(|owner| {
                owner.symbol == root && owner.scope_depth == 0 && owner.origin == owner.declaration
            })
        } else if self
            .indexed_formal
            .is_some_and(|site| site.is_shared_formal(root))
        {
            !state.values.iter().any(|owner| owner.symbol == root)
        } else {
            state.values.iter().any(|owner| {
                owner.symbol == root && owner.scope_depth > 0 && owner.origin == owner.declaration
            })
        };
        trace.binding == tx.binding()
            && trace.source.call() == loan.call()
            && trace.source.argument() == loan.argument()
            && trace.origin == *loan.target()
            && trace.begin == loan.begin_span()
            && loan.kind() == crate::ownership_checking::LoanKind::Shared
            && place.is_root()
            && self.loop_boundaries.is_empty()
            && state.lambda.is_none()
            && state.iterations.is_empty()
            && matches!(tx.point(), UnitDropPoint::AfterStatement(_))
            && valid_owner
    }

    fn end_selected_borrow_bindings(
        &mut self,
        point: PlannerDropPoint,
        state: &mut ValueState,
        selected: &std::collections::BTreeSet<UnitSymbolId>,
    ) {
        type DropCause = Option<super::action_source::BindingDropCause>;
        type BindingRetirement = (UnitSymbolId, DropCause, Batch, DropCause, DropCause);
        let mut roots: Vec<BindingRetirement> = Vec::new();
        for index in (0..state.borrow_bindings.len()).rev() {
            let binding = state.borrow_bindings[index];
            if !selected.contains(&binding) {
                continue;
            }
            state.borrow_bindings.remove(index);
            self.end_selected_nested_local_binding(binding, point, state);
            let transport = self.finish_borrow_binding_transport(binding, point, state);
            let fact = BorrowBindingEndFact {
                binding,
                point: point.into_unit(self.checker.source_unit),
            };
            let record_index = self.iteration_actions.break_checkpoint();
            let binding_end = self.iteration_actions.end_borrow_binding(fact);
            super::nested_range_binding::end(self, binding, point, state, &binding_end);
            self.checker.fresh_list_body.binding_end(
                binding,
                point.into_unit(self.checker.source_unit),
                record_index,
            );
            let child_retirement =
                self.retire_borrow_binding_child(binding, point, binding_end.clone(), state);
            let (parent_retirement, auxiliary_retirement, use_set_cause) = transport
                .map(|(transaction, mut pending)| {
                    let use_set_cause = pending.close_use_set_retirement(
                        &mut self.iteration_actions,
                        &transaction,
                        &binding_end,
                    );
                    let indexed_local = self.is_local_indexed_retirement(&transaction, state);
                    let (parent, auxiliary) = pending.publish_retirement(
                        &mut self.iteration_actions,
                        transaction,
                        binding_end,
                        indexed_local,
                    );
                    (parent, auxiliary, use_set_cause)
                })
                .unwrap_or((None, None, None));
            let cause = parent_retirement.clone().and_then(|retirement| {
                self.iteration_actions
                    .binding_drop_cause(binding, retirement)
            });
            let aux_cause = auxiliary_retirement.and_then(|retirement| {
                self.iteration_actions
                    .auxiliary_binding_drop_cause(binding, retirement.clone())
                    .or_else(|| {
                        self.iteration_actions
                            .distinct_auxiliary_binding_drop_cause(binding, retirement.clone())
                    })
                    .or_else(|| {
                        self.iteration_actions
                            .later_auxiliary_binding_drop_cause(binding, retirement)
                    })
            });
            let aux_cause = aux_cause.or(use_set_cause);
            if let Some(fact) = self.borrow_binding_by_symbol(binding)
                && let crate::ownership_checking::UnitLoanTarget::Place(place) = &fact.origin
            {
                if let Some((_, existing, batch, auxiliary, indexed)) = roots
                    .iter_mut()
                    .find(|(root, _, _, _, _)| *root == place.root())
                {
                    // Preserve the old single cleanup attempt, but no binding wins ambiguity.
                    *existing = None;
                    *auxiliary = None;
                    *indexed = None;
                    self.iteration_actions
                        .invalidate_auxiliary_root(place.root());
                    self.iteration_actions
                        .invalidate_distinct_auxiliary_root(place.root());
                    self.iteration_actions
                        .invalidate_later_auxiliary_root(place.root());
                    batch.observe(child_retirement, parent_retirement, &self.iteration_actions);
                } else {
                    let indexed = parent_retirement.as_ref().and_then(|retirement| {
                        // This staged producer/consumer contract is still singleton.
                        let [trace] = self
                            .checker
                            .borrow_results
                            .indexed_binding_traces
                            .as_slice()
                        else {
                            return None;
                        };
                        if trace.binding != binding {
                            return None;
                        }
                        let owner = state
                            .values
                            .iter()
                            .find(|value| value.symbol == place.root())?;
                        self.iteration_actions.indexed_local_drop_cause(
                            binding,
                            trace.source.call(),
                            retirement.clone(),
                            owner,
                            self.indexed_formal
                                .is_some_and(|site| site.matches_owned_formal(owner.symbol)),
                        )
                    });
                    roots.push((
                        place.root(),
                        cause,
                        Batch::first(child_retirement, parent_retirement),
                        aux_cause,
                        indexed,
                    ));
                }
            }
        }
        for (root, cause, batch, auxiliary, indexed) in roots {
            let live = match point {
                PlannerDropPoint::AfterStatement(id) => {
                    self.liveness.statement_after[id.index()].contains(&root)
                }
                _ => true,
            };
            let cause = cause.or_else(|| batch.cause());
            let cause = self
                .iteration_actions
                .preserve_existing_drop_cause(root, cause, auxiliary);
            if !live {
                self.drop_named_asap_with_binding_drop(point, root, state, cause.or(indexed));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ownership_checking::{
        BorrowSourceLoan, RangeUseSite, compilation_unit::formed_tests::Fixture,
    };

    #[test]
    fn range_use_index_keeps_first_fact_and_does_not_alias_source_local_ids() {
        let fixture = Fixture::new(&[("a.ko", "fun a(): Int = 1"), ("b.ko", "fun b(): Int = 2")]);
        let a = UnitExpressionId::new(fixture.source(0), fixture.expression(0, "1"));
        let b = UnitExpressionId::new(fixture.source(1), fixture.expression(1, "2"));
        assert_eq!(a.expression(), b.expression(), "same local AST handle");
        let fact = |expression, site| RangeUseFact {
            expression,
            source_loan: BorrowSourceLoan {
                call: expression,
                argument: expression,
            },
            upstream_source: None,
            origin: UnitLoanTarget::Temporary(expression),
            site,
        };
        let facts = [
            fact(a, RangeUseSite::Iteration),
            fact(b, RangeUseSite::Call(b)),
            fact(a, RangeUseSite::Call(a)),
        ];
        let index = index_range_uses(&facts);
        assert_eq!(index.len(), 2);
        assert!(std::ptr::eq(index[&a], &facts[0]));
        assert!(std::ptr::eq(index[&b], &facts[1]));
        assert!(!index_range_uses(&[]).contains_key(&a));
    }
}
