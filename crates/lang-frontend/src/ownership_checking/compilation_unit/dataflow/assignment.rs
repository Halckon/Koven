//! Ordinary assignment commits and rollback, including a single closure environment transfer.

use crate::{
    ast::ExpressionId,
    diagnostic::{Diagnostic, Severity},
    ownership_checking::OwnershipBindingKind,
    parser::{AssignmentOperator, Expression},
    type_checking::{
        ExpressionCategory, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
    },
};

use super::{AccessKind, Checker, ExpressionUse, Flows, OwnershipCheckingError, State};

impl Checker<'_> {
    /// `mk().f = v`：字段链的根是临时值。临时值不是可变 place，与 `&mk().f` 一样不能写入。
    fn assigns_temporary_field(
        &self,
        target: ExpressionId,
    ) -> Result<bool, OwnershipCheckingError> {
        let mut root = target;
        let mut projected = false;
        loop {
            let id = self.unit_expression(root);
            if let Expression::Group { expression } =
                self.parsed.ast().expressions().get(root)?.payload()
            {
                root = *expression;
                continue;
            }
            match self.typed.aggregate_projection(id) {
                Some(field) if field.kind() == UnitAggregateProjectionKind::Field => {
                    let UnitAggregateProjectionReceiver::Expression(receiver) = field.receiver()
                    else {
                        return Ok(false);
                    };
                    root = receiver.expression();
                    projected = true;
                }
                _ => {
                    return Ok(projected
                        && self.typed.expression_category(id)
                            == Some(ExpressionCategory::Temporary));
                }
            }
        }
    }

    pub(super) fn check_assignment(
        &mut self,
        assignment: ExpressionId,
        target: ExpressionId,
        operator: AssignmentOperator,
        value: ExpressionId,
        mut state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        if let Some(cursor) = self.cursor_rebind_target(target, operator, &state)? {
            return self.check_borrow_rebind(assignment, cursor, value, state);
        }
        let entry_state = state.clone();
        let closure = self.closure_origins(value, &state)?;
        let source = self.expression_root_symbol(value)?;
        let root = self
            .place(target)?
            .filter(|place| place.is_root())
            .map(|place| place.root());
        if let Some(root) = root {
            state.replacements.push(root);
        }
        let diagnostic_count = self.diagnostics.len();
        let fact_lengths = (
            self.loans.len(),
            self.value_deliveries.len(),
            self.receiver_facts.len(),
            self.rc_effects.len(),
            self.construction_plans.len(),
            self.non_null_assertions.len(),
            self.ownership_primitives.len(),
            self.field_replacements.len(),
            self.formed_owned_locals.len(),
            self.receiver_activations.len(),
            self.borrow_results.call_uses.len(),
            self.borrow_results.range_uses.len(),
        );
        let nullable_when_checkpoint = self.nullable_whens.clone();
        let usage = ExpressionUse::Consume {
            parameter_span: None,
        };
        // A stored environment in an element or caller-owned Inout root
        // outlives this capture scope. Inspect escaping control tails while
        // their branch-local bindings are still available.
        let element_assignment = self.element_place_descriptor(target)?.is_some();
        let element_field = self.element_field_place(target)?.is_some();
        let caller_storage = root.is_some_and(|root| {
            self.bindings
                .get(&root)
                .is_some_and(|binding| binding.kind() == OwnershipBindingKind::Exclusive)
        });
        let mut flows = if element_assignment {
            // Evaluate receiver and index once, without acquiring an element loan.
            let mut flows = self.check_assignment_address(target, state)?;
            if let Some(next) = flows.next.take() {
                flows.merge(self.check_escaping_expression(value, next, usage)?);
            }
            flows
        } else if element_field {
            self.check_element_field_value(assignment, target, value, state)?
        } else if caller_storage {
            self.check_escaping_expression(value, state, usage)?
        } else {
            // Only mutable field storage escapes here. Preserve the existing
            // immutable-target diagnostic and ordinary local assignment paths.
            let field = self.place(target)?.is_some_and(|place| {
                !place.fields().is_empty()
                    || self.symbol_kind(place.root())
                        == Some(crate::name_resolution::SymbolKind::Field)
            });
            let mut actual = value;
            let elvis = loop {
                match self.parsed.ast().expressions().get(actual)?.payload() {
                    Expression::Group { expression } => actual = *expression,
                    Expression::Binary {
                        operator: crate::parser::BinaryOperator::Elvis,
                        ..
                    } => break true,
                    _ => break false,
                }
            };
            if field && elvis && self.is_mutable_place(target)? {
                self.check_escaping_expression(value, state, usage)?
            } else {
                self.check_expression(value, state, usage)?
            }
        };
        if root.is_some() {
            for state in flows.states_mut() {
                state.replacements.pop();
            }
        }
        if self.diagnostics.len() != diagnostic_count {
            self.rollback_facts(fact_lengths);
            self.nullable_whens = nullable_when_checkpoint;
            return Ok(Self::restore_flow_states(flows, &entry_state));
        }
        let target_span = self.parsed.ast().expressions().get(target)?.span();
        let place = self.borrowed_operand_place(target)?;
        let rc_receiver = self.rc_value_receiver(target)?;
        let box_receiver = self.box_value_owner(target)?;
        let temporary_field = place.is_none() && self.assigns_temporary_field(target)?;
        if (place.is_some() || rc_receiver.is_some() || box_receiver.is_some() || temporary_field)
            && !self.is_mutable_place(target)?
        {
            let mut diagnostic = Diagnostic::new(
                self.sources,
                Severity::Error,
                self.codes.immutable_inout,
                "assignment target is not a mutable place",
                target_span,
            )?;
            if let Some(place) = &place {
                let declaration = place.fields().last().copied().unwrap_or(place.root());
                diagnostic.add_label(
                    self.sources,
                    self.symbol_span(declaration)?,
                    "immutable binding declared here",
                )?;
            } else if let Some(receiver) = rc_receiver {
                diagnostic.add_label(
                    self.sources,
                    self.parsed.ast().expressions().get(receiver)?.span(),
                    "Rc owner provides shared access to the payload",
                )?;
            }
            if let Some(receiver) = box_receiver {
                diagnostic.add_label(
                    self.sources,
                    self.parsed.ast().expressions().get(receiver)?.span(),
                    "Box.value is read only",
                )?;
            }
            self.diagnostics.push(diagnostic);
            self.rollback_facts(fact_lengths);
            self.nullable_whens = nullable_when_checkpoint;
            return Ok(Self::restore_flow_states(flows, &entry_state));
        }
        let Some(state) = flows.next.as_mut() else {
            return Ok(flows);
        };
        if place.as_ref().is_some_and(|place| {
            element_field
                || !place.fields().is_empty()
                || self.symbol_kind(place.root()) == Some(crate::name_resolution::SymbolKind::Field)
        }) {
            self.reject_borrowed_closure_escape(value, state)?;
            if self.diagnostics.len() == diagnostic_count
                && let Some(witnesses) = state
                    .escape_witnesses
                    .results
                    .get(&self.unit_expression(value))
                && !witnesses.is_empty()
            {
                self.reject_borrowed_closure_roots(value, state, witnesses.clone())?;
            }
            if self.diagnostics.len() != diagnostic_count {
                self.rollback_facts(fact_lengths);
                self.nullable_whens = nullable_when_checkpoint;
                return Ok(Self::restore_flow_states(flows, &entry_state));
            }
        }
        let closure = if closure.is_empty() {
            state
                .closure_results
                .get(&self.unit_expression(value))
                .cloned()
                .unwrap_or_default()
        } else {
            closure
        };
        if element_field {
            // 只替换元素里的字段，容器绑定及其闭包来源都不变。
            if let Some(place) = place
                && (operator == AssignmentOperator::Assign
                    || self.access_place(&place, AccessKind::Read, target_span, None, state)?)
                && self.access_place(&place, AccessKind::Mutation, target_span, None, state)?
            {
                self.prove_element_field(target)?;
            }
            if self.diagnostics.len() != diagnostic_count {
                self.rollback_facts(fact_lengths);
                self.nullable_whens = nullable_when_checkpoint;
                return Ok(Self::restore_flow_states(flows, &entry_state));
            }
        } else if let Some(place) = place {
            if place.is_root() && !self.allow_move_only_capture_transport(value, state, &closure)? {
                self.rollback_facts(fact_lengths);
                self.nullable_whens = nullable_when_checkpoint;
                return Ok(Self::restore_flow_states(flows, &entry_state));
            }
            if operator != AssignmentOperator::Assign {
                self.access_place(&place, AccessKind::Read, target_span, None, state)?;
            }
            let accepted = if place.is_root()
                && let Some(capture) = state.immutable_captures.get(&place.root()).copied()
                && capture.exclusive_assignment.is_some()
                && self
                    .typed
                    .assignment(self.unit_expression(assignment))
                    .is_some()
            {
                if capture.write_allowed {
                    // The environment owns this permission. Preserve the
                    // non-owning status and still check any loans in the body.
                    state.immutable_captures.remove(&place.root());
                    let result =
                        self.access_place(&place, AccessKind::Mutation, target_span, None, state);
                    state.immutable_captures.insert(place.root(), capture);
                    result?
                } else {
                    self.emit_exclusive_capture_unavailable(target_span, capture.origin)?;
                    false
                }
            } else {
                self.access_place(&place, AccessKind::Mutation, target_span, None, state)?
            };
            if accepted && operator == AssignmentOperator::Assign && place.fields().is_empty() {
                let root = place.root();
                if place.is_root() {
                    // Explicit replacement commits even inside an enclosing RHS for this root.
                    let assignment = self.unit_expression(assignment);
                    if let Some(arm) = &mut self.range_join_arm {
                        arm.commit(assignment, root, state);
                    }
                    if let Some(site) = &mut self.alias_range_replacement {
                        site.commit(assignment, root);
                    }
                    self.replacement_choice
                        .before_commit(assignment, root, &closure, state);
                    self.release_closure_except(root, &closure, state);
                    if let Some(source) = source {
                        state.closures.remove(&source);
                    }
                    if !closure.is_empty() {
                        state.closures.insert(root, closure);
                    }
                    self.replacement_choice
                        .after_commit(assignment, root, state);
                }
                self.bind_callable_symbol(root, state);
                state.moved.remove(&root);
                if place.is_root()
                    && !self.expression_live_after[assignment.index()].contains(&root)
                {
                    self.release_closure(root, state);
                }
            }
            if self.diagnostics.len() != diagnostic_count {
                self.rollback_facts(fact_lengths);
                self.nullable_whens = nullable_when_checkpoint;
                return Ok(Self::restore_flow_states(flows, &entry_state));
            }
            if accepted && operator == AssignmentOperator::Assign && place.is_root() {
                self.replace_mutable_escape_witness(place.root(), value, state);
                self.record_loop_escape_write(place.root(), value, state);
            }
        } else if !element_assignment {
            // Element prefixes were already evaluated before the RHS, even for
            // temporary receivers without a named place.
            flows = self.chain_expression(flows, target, ExpressionUse::Read)?;
            // 临时容器或嵌套在元素字段中的容器没有元素 place，不能凭读取事实放行写入。
            self.element_field_reads
                .remove(&self.unit_expression(target));
            if self.diagnostics.len() != diagnostic_count {
                self.rollback_facts(fact_lengths);
                self.nullable_whens = nullable_when_checkpoint;
                return Ok(Self::restore_flow_states(flows, &entry_state));
            }
        }
        Ok(flows)
    }

    pub(super) fn rollback_facts(
        &mut self,
        lengths: (
            usize,
            usize,
            usize,
            usize,
            usize,
            usize,
            usize,
            usize,
            usize,
            usize,
            usize,
            usize,
        ),
    ) {
        self.loans.truncate(lengths.0);
        self.value_deliveries.truncate(lengths.1);
        self.receiver_facts.truncate(lengths.2);
        self.rc_effects.truncate(lengths.3);
        self.construction_plans.truncate(lengths.4);
        self.non_null_assertions.truncate(lengths.5);
        self.ownership_primitives.truncate(lengths.6);
        self.field_replacements.truncate(lengths.7);
        self.formed_owned_locals.truncate(lengths.8);
        self.receiver_activations.truncate(lengths.9);
        // A consumer cannot outlive the source loan removed by this transaction.
        self.borrow_results.call_uses.truncate(lengths.10);
        self.rollback_range_uses(lengths.11);
    }

    fn restore_flow_states(mut flows: Flows, entry: &State) -> Flows {
        for state in flows.states_mut() {
            *state = entry.clone();
        }
        flows
    }
}
