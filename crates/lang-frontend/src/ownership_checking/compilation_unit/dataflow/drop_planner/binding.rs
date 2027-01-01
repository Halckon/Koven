//! 局部变量建立：owned 义务与显式 shared 结果生命周期。
use super::*;

impl DropPlanner<'_, '_> {
    fn indexed_local_generation(
        &self,
        kind: crate::parser::VariableKind,
        symbol: UnitSymbolId,
        initializer: ExpressionId,
    ) -> Option<std::sync::Arc<()>> {
        let [trace] = self
            .checker
            .borrow_results
            .indexed_binding_traces
            .as_slice()
        else {
            return None;
        };
        use crate::type_checking::{ContainerConstructionKind, SequentialContainerKind};
        let typed = self.checker.typed;
        let initializer = self.checker.unit_expression(initializer);
        if self.checker.indexed_publication_obligations.is_none()
            || kind != crate::parser::VariableKind::Val
            || !self.loop_boundaries.is_empty()
            || self.scope_depth == 0
            || !matches!(&trace.origin, crate::ownership_checking::UnitLoanTarget::Place(place) if place.is_root() && place.root() == symbol)
            || !self.loan_provenance().formed_owned.contains(&symbol)
            || !typed
                .container_construction(initializer)
                .is_some_and(|descriptor| {
                    descriptor.kind() == ContainerConstructionKind::ListForm
                        && descriptor.container() == SequentialContainerKind::List
                        && Some(descriptor.container_type()) == typed.symbol_type(symbol)
                })
            || typed.expression_falls_through(initializer) != Some(true)
        {
            return None;
        }
        // Called only after successful evaluation at the actual immutable binding.
        // The separate final construction check still owns the initializer contract.
        Some(std::sync::Arc::new(()))
    }

    pub(super) fn local_variable(
        &mut self,
        id: StatementId,
        declaration: ItemId,
        state: &mut ValueState,
    ) -> Result<bool, OwnershipCheckingError> {
        let Item::Variable {
            kind,
            name,
            initializer,
            ..
        } = self
            .checker
            .parsed
            .ast()
            .items()
            .get(declaration)?
            .payload()
            .clone()
        else {
            return Ok(true);
        };
        if kind.borrow_marker().is_some() {
            self.reject_owner_expression(
                initializer,
                crate::ownership_checking::UnitOwnerUnsupportedReason::Syntax,
            );
            if let Some(binding) = self.checker.marker_symbol(name).copied() {
                self.binding_depths.insert(binding, self.scope_depth);
                state.pending_borrow_results.push(binding);
            }
            let observation_depth = state.borrow_initializer_sources.len();
            if let Some(source) = self.borrow_initializer_candidate(initializer) {
                state.borrow_initializer_sources.push(source);
            }
            let continues = self.expression(initializer, DropExpressionUse::Read, state)?;
            state.borrow_initializer_sources.truncate(observation_depth);
            if let Some(binding) = self.checker.marker_symbol(name).copied() {
                state
                    .pending_borrow_results
                    .retain(|pending| *pending != binding);
                if continues {
                    self.take_selected_nested_local_binding(binding, initializer, state);
                    super::nested_range_binding::bind(self, binding, initializer, state);
                }
                self.commit_borrow_call_handoff(binding, continues, state);
                if continues {
                    state.borrow_bindings.push(binding);
                    self.commit_borrow_binding_child(binding, initializer, state);
                }
            }
            if !continues {
                return Ok(false);
            }
            return Ok(true);
        }
        self.begin_alias_binding(id, state);
        let closure = self.closure_origin(initializer, state)?;
        let closure_asap = self.closure_value_asap(initializer, state)?;
        let pure_selection = kind == crate::parser::VariableKind::Val
            && self.selects_pure_closure(initializer, state)?;
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        if let Some(symbol) = self.checker.marker_symbol(name).copied() {
            super::private_lexical_1498::lexical_binding(
                self,
                id,
                initializer,
                symbol,
                state,
                true,
            );
        }
        let result =
            self.evaluate_owner_expression(initializer, DropExpressionUse::Consume, state)?;
        if !result.continues {
            return Ok(false);
        }
        if let Some(symbol) = self.checker.marker_symbol(name).copied()
            && !self.checker.is_move_only_variable(symbol)
        {
            self.owner_loop.bridge_scalar_completed(
                UnitStatementId::new(self.checker.source_unit, id),
                symbol,
                self.checker.unit_expression(initializer),
            );
        }
        if let Some(symbol) = self.checker.marker_symbol(name).copied()
            && self.checker.is_move_only_variable(symbol)
        {
            self.binding_depths.insert(symbol, self.scope_depth);
            state.insert(OwnedValue {
                indexed_generation: self.indexed_local_generation(kind, symbol, initializer),
                owner: self.bound_owner(symbol, initializer, result.owner),
                symbol,
                origin: marker_span(name),
                declaration: marker_span(name),
                scope_depth: self.scope_depth,
            });
            super::receiver_loan_end::vpl01_private::record_local_formation(
                self,
                symbol,
                initializer,
                state,
            );
            #[cfg(feature = "loan-observation-test-support")]
            super::row03_private::bound(self, id, initializer, symbol, state);
            #[cfg(any(test, feature = "loan-observation-test-support"))]
            super::private_lexical_1498::lexical_binding(
                self,
                id,
                initializer,
                symbol,
                state,
                false,
            );
            if let Some(active) = &mut self.mixed_break_active {
                active.bound(id, symbol, state);
            }
            if let Some(active) = &mut self.mixed_owned_wrapper {
                active.bound(id, initializer, symbol, state);
            }
            self.bind_replace_consumer(result.replace_consumer, initializer, symbol, state);
            self.bind_normal_header(initializer, symbol, state);
            if kind == crate::parser::VariableKind::Val {
                self.record_selected_nested_local_birth(symbol, initializer, state);
                self.partial_resource.record_member_acquisition_binding(
                    self.checker,
                    self.checker.unit_expression(initializer),
                    symbol,
                    state,
                );
            }
            self.inserted_owner(symbol, initializer);
            self.observe_retained_callback_birth(symbol, initializer, state);
            self.observe_alias_insert(id, symbol, state);
            if pure_selection {
                self.pure_selections.insert(symbol);
            }
            if let Some(closure) = closure {
                state.closures.insert(symbol, closure);
                state
                    .closure_asap
                    .insert(symbol, closure_asap == Some(true));
            }
            inherited_shared_site::record_binding(state, initializer, symbol);
            self.alias_cleanup.previous_pick.insert(id, symbol, state);
            self.comma_when.binding_installed(id, symbol, state);
            self.partial_resource.observe_suffix_binding(id, state);
            if !self.liveness.statement_after[id.index()].contains(&symbol) {
                self.drop_named_asap(PlannerDropPoint::AfterStatement(id), symbol, state);
            }
        }
        self.finish_nested_resume_statement(id, state);
        self.finish_root_suffix_statement(id, state);
        Ok(true)
    }
}
