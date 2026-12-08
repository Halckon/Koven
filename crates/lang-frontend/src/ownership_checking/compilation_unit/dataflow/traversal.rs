//! Parser AST 与保守控制流遍历；所有权效果仍由父模块统一执行。
mod field_mutability;
pub(super) use field_mutability::collect_field_mutability;

use crate::{
    ast::{ExpressionId, ItemId, StatementId},
    parser::{Expression, FunctionBody, FunctionForm, Item, Statement},
};

use super::{
    AccessKind, Checker, ExpressionUse, Flows, OwnershipCheckingError, State,
    UnitCallArgumentOwnershipContract, UnitCallArgumentOwnershipKind, UnitExpressionId,
};

pub(super) mod alias_range_replacement;
mod call_check;
mod elements;
mod expression_ast;
mod named_range_pair;
mod non_scope_statement;
mod range_join;
pub(super) use range_join::RangeJoinArm;
mod range_join_independent;
pub(super) use range_join_independent::IndependentRangeArm;

impl Checker<'_> {
    pub(super) fn is_constant_use(&self, expression: ExpressionId) -> bool {
        self.constant_use(expression).is_some()
    }

    pub(super) fn constant_use(
        &self,
        expression: ExpressionId,
    ) -> Option<&crate::type_checking::UnitConstantUseDescriptor> {
        let uses = self.typed.constants()?.uses();
        uses.binary_search_by_key(&self.unit_expression(expression), |usage| {
            usage.expression()
        })
        .ok()
        .map(|index| &uses[index])
    }

    pub(super) fn check_item(
        &mut self,
        id: ItemId,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        match self.parsed.ast().items().get(id)?.payload().clone() {
            Item::Error | Item::Constant { .. } => Ok(Flows::next(state)),
            Item::Modified { declaration, .. } => self.check_item(declaration, state),
            Item::Variable {
                kind,
                name,
                initializer,
                ..
            } => {
                if let super::VariableKind::BorrowVal(marker) = kind {
                    self.emit_borrow_binding_diagnostic(
                        crate::diagnostic::codes::BORROW_RESULT_ESCAPE,
                        "borrow binding must remain in a local scope",
                        marker,
                    )?;
                    return Ok(Flows::next(state));
                }
                let diagnostic_count = self.diagnostics.len();
                let closure = self.closure_origins(initializer, &state)?;
                let moved_closure = self.expression_root_symbol(initializer)?;
                let mut flows = self.check_expression(
                    initializer,
                    state,
                    ExpressionUse::Consume {
                        parameter_span: None,
                    },
                )?;
                if let Some(next) = flows.next.as_mut() {
                    if matches!(kind, super::VariableKind::Val | super::VariableKind::Var)
                        && self.diagnostics.len() == diagnostic_count
                        && let Some(symbol) = self.marker_symbol(name).copied()
                    {
                        self.bind_local_escape_witness(kind, symbol, initializer, next)?;
                    }
                    self.mark_available(name, next);
                    if let Some(symbol) = self.marker_symbol(name).copied() {
                        self.bind_callable_symbol(symbol, next);
                    }
                    if let Some(source) = moved_closure {
                        next.closures.remove(&source);
                    }
                    let closure = if closure.is_empty() {
                        next.closure_results
                            .get(&self.unit_expression(initializer))
                            .cloned()
                            .unwrap_or_default()
                    } else {
                        closure
                    };
                    if self.diagnostics.len() == diagnostic_count
                        && let Some(symbol) = self.marker_symbol(name).copied()
                        && !closure.is_empty()
                        && (kind != super::VariableKind::Var
                            || self.allow_move_only_capture_transport(
                                initializer,
                                next,
                                &closure,
                            )?)
                    {
                        next.closures.insert(symbol, closure);
                    }
                }
                Ok(flows)
            }
            Item::Function {
                name,
                parameters,
                form,
                type_parameters,
                extension_receiver,
                ..
            } => {
                let receiver_symbol = self
                    .typed
                    .signatures()
                    .declarations()
                    .iter()
                    .filter_map(|d| d.callable())
                    .find(|c| {
                        c.name_span() == crate::ownership_checking::borrow_result::marker_span(name)
                    })
                    .and_then(|c| c.extension_receiver_symbol());
                let borrow_source =
                    self.borrow_return_source(id, form, &parameters, receiver_symbol);
                let previous_borrow =
                    std::mem::replace(&mut self.current_borrow_return, borrow_source);
                let previous_receiver = self.current_receiver;
                self.current_receiver = match name {
                    super::NameMarker::Present(_) => self.receiver_context(name),
                    _ => self.missing_name_receiver(id, name)?,
                };
                let mut function_state = State::default();
                for parameter in parameters {
                    if let Some(symbol) = self.marker_symbol(parameter.name).copied() {
                        self.seed_callable_parameter(symbol, &mut function_state);
                    }
                }
                let previous_return = self.enter_callable(name);
                #[cfg(feature = "d10-catalog-experiment")]
                let previous_producer = self.loan_producers.enter_item(self.source_unit, id, false);
                let member = match &form {
                    FunctionForm::Explicit {
                        body: FunctionBody::Block(body),
                        ..
                    } if self.current_receiver.is_none()
                        && !self.constant_control
                        && type_parameters.is_empty()
                        && extension_receiver.is_none() =>
                    {
                        self.indexed_copy_use(*body)?
                    }
                    _ => None,
                };
                let prior = std::mem::replace(&mut self.active_indexed_copy_use, member);
                let indexed_caller = self
                    .indexed_caller_item
                    .replace(crate::type_checking::UnitItemId::new(self.source_unit, id));
                let result = self.check_function(form, function_state);
                self.indexed_caller_item = indexed_caller;
                self.active_indexed_copy_use = prior;
                #[cfg(feature = "d10-catalog-experiment")]
                self.loan_producers.restore(previous_producer);
                self.leave_callable(previous_return);
                self.current_borrow_return = previous_borrow;
                self.current_receiver = previous_receiver;
                result?;
                Ok(Flows::next(state))
            }
            Item::Classifier(classifier) => {
                if let Some(body) = classifier.body {
                    for member in body.members {
                        self.check_item(member, State::default())?;
                    }
                }
                Ok(Flows::next(state))
            }
            Item::Companion(companion) => {
                for member in companion.body.members {
                    self.check_item(member, State::default())?;
                }
                Ok(Flows::next(state))
            }
            Item::Deinit { body, .. } => {
                let declaration_span = self.parsed.ast().items().get(id)?.span();
                let receiver = self
                    .typed
                    .signatures()
                    .declarations()
                    .iter()
                    .filter_map(|declaration| declaration.nominal())
                    .filter_map(|nominal| nominal.deinit())
                    .find(|deinit| {
                        deinit.item() == crate::type_checking::UnitItemId::new(self.source_unit, id)
                    })
                    .map(|deinit| super::ReceiverContext {
                        owner: deinit.owner(),
                        mode: deinit.receiver_mode(),
                        ty: deinit.receiver_type(),
                        declaration_span,
                    });
                let previous_receiver = std::mem::replace(&mut self.current_receiver, receiver);
                #[cfg(feature = "d10-catalog-experiment")]
                let previous_producer = self.loan_producers.enter_item(self.source_unit, id, true);
                let indexed_caller = self.indexed_caller_item.take();
                let result = self.check_statement(body, State::default());
                self.indexed_caller_item = indexed_caller;
                #[cfg(feature = "d10-catalog-experiment")]
                self.loan_producers.restore(previous_producer);
                self.current_receiver = previous_receiver;
                result?;
                Ok(Flows::next(state))
            }
        }
    }

    fn check_function(
        &mut self,
        form: FunctionForm,
        state: State,
    ) -> Result<(), OwnershipCheckingError> {
        match form {
            FunctionForm::ImplicitUnitAbsent => {}
            FunctionForm::ImplicitUnitBlock(body) => {
                self.check_function_block(body, state)?;
            }
            FunctionForm::Explicit { body, .. } => match body {
                FunctionBody::Absent => {
                    if let Some(context) = self.current_borrow_return {
                        let source = context.source();
                        self.diagnostics.push(crate::diagnostic::Diagnostic::new(
                            self.sources,
                            crate::diagnostic::Severity::Error,
                            crate::diagnostic::codes::catalog()?
                                .resolve(crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW)?,
                            "borrow result declaration has no body proving its origin",
                            source.marker,
                        )?);
                    }
                }
                FunctionBody::Expression { expression, .. } => {
                    self.check_return_expression(
                        expression,
                        state,
                        ExpressionUse::Consume {
                            parameter_span: None,
                        },
                    )?;
                }
                FunctionBody::Block(body) => {
                    self.check_function_block(body, state)?;
                }
            },
        }
        Ok(())
    }

    fn check_function_block(
        &mut self,
        body: StatementId,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let previous = self.replacement_choice.function_body.replace(body);
        let result = self.check_statement(body, state);
        self.replacement_choice.function_body = previous;
        result
    }

    pub(super) fn check_statement(
        &mut self,
        id: StatementId,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        self.prefix_init_before(id, &state);
        self.no_carry_update_before(id, &state);
        let statement = self.parsed.ast().statements().get(id)?.payload().clone();
        match statement {
            Statement::Block { elements }
            | Statement::LambdaBody { elements }
            | Statement::ControlBody { elements } => {
                let checked = self.check_borrow_scope(id, &elements, state)?;
                self.finish_checked_statement(id, false, checked)
            }
            Statement::For { source, body, .. } => {
                self.check_counted_iteration_statement(id, source, body, state)
            }
            other => self.check_non_scope_statement(id, other, state),
        }
    }

    // Do not reserve the counted-loop entry and exit states in every recursive
    // statement frame: nested ordinary loop/when/block bodies never need them.
    #[inline(never)]
    fn check_counted_iteration_statement(
        &mut self,
        id: StatementId,
        source: ExpressionId,
        body: StatementId,
        mut state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        use super::escape_witness::IterationWitness;
        let (witness, opaque) = if let Some(skipped) = self.take_conditional_for_skip(id) {
            (IterationWitness::Conditional(skipped), false)
        } else {
            let (count, opaque) = self.begin_for_escape_witness(source, &mut state);
            (IterationWitness::Count(count), opaque)
        };
        let mut checked = self.check_iteration(id, source, body, state, witness)?;
        if opaque {
            checked.finish_loop_escape_shadow(false);
        }
        self.finish_checked_statement(id, true, checked)
    }

    pub(super) fn check_elements(
        &mut self,
        elements: &[StatementId],
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        self.check_element_prefix(elements, elements.len(), state)
    }

    pub(super) fn check_expression_inner(
        &mut self,
        id: ExpressionId,
        state: State,
        usage: ExpressionUse,
        escaping: bool,
    ) -> Result<super::callable_provenance::ExpressionStep, OwnershipCheckingError> {
        use super::callable_provenance::ExpressionStep;
        if let Some(descriptor) = self.constant_use(id) {
            let kind = if matches!(
                descriptor.value(),
                crate::type_checking::ConstValue::String(_)
            ) {
                crate::ownership_checking::ConstantMaterializationKind::StringTemporary
            } else {
                crate::ownership_checking::ConstantMaterializationKind::InlineCopy
            };
            self.constant_materializations.insert(
                self.unit_expression(id),
                super::super::constant::UnitConstantMaterializationPlan {
                    descriptor: descriptor.clone(),
                    kind,
                },
            );
            return Ok(ExpressionStep::Complete(Flows::next(state)));
        }
        if let Some(descriptor) = self
            .construction_descriptors
            .get(&self.unit_expression(id))
            .cloned()
        {
            return self
                .check_construction(descriptor, state, usage)
                .map(ExpressionStep::Complete);
        }
        if let Some(descriptor) = self
            .typed
            .diagnostic_integer_operation(self.unit_expression(id))
        {
            let flows = self.check_expression(
                descriptor.receiver().expression(),
                state,
                ExpressionUse::Read,
            )?;
            return match descriptor.argument() {
                Some(argument) => {
                    self.chain_expression(flows, argument.expression(), ExpressionUse::Read)
                }
                None => Ok(flows),
            }
            .map(ExpressionStep::Complete);
        }
        if let Some(descriptor) = self.typed.container_size(self.unit_expression(id)) {
            return self
                .check_shared_receiver_read(descriptor.expression(), descriptor.receiver(), state)
                .map(ExpressionStep::Complete);
        }
        if let Some(descriptor) = self.typed.diagnostic_range_size(self.unit_expression(id)) {
            return self
                .check_shared_receiver_read(descriptor.expression(), descriptor.receiver(), state)
                .map(ExpressionStep::Complete);
        }
        if let Some(descriptor) = self.typed.map_size(self.unit_expression(id)) {
            return self
                .check_shared_receiver_read(descriptor.expression(), descriptor.receiver(), state)
                .map(ExpressionStep::Complete);
        }
        if let Some(descriptor) = self.typed.string_operation(self.unit_expression(id)) {
            return self
                .check_string_operation(descriptor, state)
                .map(ExpressionStep::Complete);
        }
        if let Some(descriptor) = self.typed.rc_operation(self.unit_expression(id)) {
            return self
                .check_rc_operation(descriptor, state, usage)
                .map(ExpressionStep::Complete);
        }
        if let Expression::Group { expression } = self.parsed.ast().expressions().get(id)?.payload()
        {
            return Ok(ExpressionStep::Group(*expression, state));
        }
        self.check_expression_ast(id, state, usage, escaping)
            .map(ExpressionStep::Complete)
    }
}

impl Checker<'_> {
    pub(super) fn chain_expression(
        &mut self,
        mut flows: Flows,
        id: ExpressionId,
        usage: ExpressionUse,
    ) -> Result<Flows, OwnershipCheckingError> {
        if let Some(next) = flows.next.take() {
            flows.merge(self.check_expression(id, next, usage)?);
        }
        Ok(flows)
    }

    pub(super) fn is_place_symbol(&self, symbol: crate::name_resolution::UnitSymbolId) -> bool {
        matches!(
            self.symbol_kind(symbol),
            Some(
                crate::name_resolution::SymbolKind::Variable
                    | crate::name_resolution::SymbolKind::Field
                    | crate::name_resolution::SymbolKind::ValueParameter
                    | crate::name_resolution::SymbolKind::LambdaParameter
                    | crate::name_resolution::SymbolKind::ForBinding
                    | crate::name_resolution::SymbolKind::DestructuringBinding
            )
        )
    }
}

impl Checker<'_> {
    pub(super) const fn unit_expression(&self, expression: ExpressionId) -> UnitExpressionId {
        UnitExpressionId::new(self.source_unit, expression)
    }
}
