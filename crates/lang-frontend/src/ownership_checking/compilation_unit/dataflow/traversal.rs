//! Parser AST 与保守控制流遍历；所有权效果仍由父模块统一执行。

use crate::{
    ast::{ExpressionId, ItemId, StatementId},
    parser::{Expression, FunctionBody, FunctionForm, Item, Statement},
};

use super::{
    AccessKind, Checker, ExpressionUse, Flows, OwnershipCheckingError, State,
    UnitCallArgumentOwnershipContract, UnitCallArgumentOwnershipKind, UnitExpressionId,
};

pub(super) mod alias_range_replacement;
mod elements;
mod expression_ast;
mod named_range_pair;
mod non_scope_statement;
mod range_join;
pub(super) use range_join::RangeJoinArm;
mod range_join_independent;
pub(super) use range_join_independent::IndependentRangeArm;

/// Collect declaration-owned permissions once; callers may project fields from any source.
pub(super) fn collect_field_mutability(
    inputs: &[super::SourceUnitInput<'_>],
    names: &super::CompilationUnitNames,
) -> Result<
    std::collections::BTreeMap<super::UnitSymbolId, super::VariableKind>,
    OwnershipCheckingError,
> {
    let mut fields = std::collections::BTreeMap::new();
    for source in names.source_units() {
        let parsed = inputs
            .iter()
            .find(|input| input.source_id() == source.resolution().source_id())
            .ok_or(OwnershipCheckingError::InvalidUnitSource {
                source_unit: source.source_unit().index(),
            })?
            .parsed();
        let symbols: std::collections::BTreeMap<_, _> = source
            .resolution()
            .symbols()
            .iter()
            .map(|symbol| (super::span_key(symbol.span()), symbol.id()))
            .collect();
        // The AST arena includes nested/modified classifiers; each declaration is visited once.
        for (_, item) in parsed.ast().items().iter() {
            let Item::Classifier(classifier) = item.payload() else {
                continue;
            };
            if let Some(constructor) = &classifier.primary_constructor {
                for field in &constructor.fields {
                    if let super::NameMarker::Present(span) = field.name
                        && let Some(&symbol) = symbols.get(&super::span_key(span))
                    {
                        fields.insert(
                            super::UnitSymbolId::new(source.source_unit(), symbol),
                            field.kind,
                        );
                    }
                }
            }
        }
    }
    Ok(fields)
}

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
                let borrow_source = self.borrow_return_source(form, &parameters, receiver_symbol);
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
                let result = self.check_function(form, function_state);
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
                let result = self.check_statement(body, State::default());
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
                    if let Some(source) = self.current_borrow_return {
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
            return self
                .check_expression(
                    descriptor.receiver().expression(),
                    state,
                    ExpressionUse::Read,
                )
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

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn check_call_inner(
        &mut self,
        id: ExpressionId,
        callee: ExpressionId,
        arguments: &[crate::parser::CallArgument],
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        if arguments.len() == 3 {
            self.consider_mixed_range_return(id, &state);
        }
        let diagnostic_count = self.diagnostics.len();
        let call = self.unit_expression(id);
        let contracts = self
            .contracts_by_call
            .get(&call)
            .cloned()
            .unwrap_or_default();
        let receiver_contract = self.receiver_contracts_by_call.get(&call).copied();
        let guarded = arguments
            .first()
            .and_then(|arg| self.imported_member_guard(id, arg.value));
        let rewind = guarded.map(|_| {
            (
                self.loans.len(),
                self.receiver_facts.len(),
                self.value_deliveries.len(),
            )
        });
        let mut staged_use = None;
        let mut staged_receiver = None;
        let mut observed_guard = None;
        let mut pending_pair = super::range_construction::PendingDirectRangePair::begin(self, call);
        let mut pending_mixed = super::range_construction::PendingMixedRangePair::begin(self, call);
        if !contracts.is_empty() && contracts.len() != arguments.len() {
            return Err(OwnershipCheckingError::InvalidUnitCall {
                source_unit: self.source_unit.index(),
                expression: id.index(),
            });
        }
        let prior_callback = self.begin_callback_prefix(call, arguments);
        let prior_named = self.begin_named_callable_prefix(call, callee, arguments, &state);
        let mut receiver_expression = None;
        let consume = self.typed.map_consume(call).is_some();
        let mut receiver_admitted = true;
        let mut computed = None;
        let mut flows = if let Some(contract) = receiver_contract {
            match contract.source() {
                crate::type_checking::UnitCallReceiverOrigin::Expression(receiver) => {
                    if receiver.source_unit() != self.source_unit {
                        return Err(OwnershipCheckingError::InvalidUnitCall {
                            source_unit: self.source_unit.index(),
                            expression: id.index(),
                        });
                    }
                    receiver_expression = Some(receiver.expression());
                    let usage = match contract.kind() {
                        UnitCallArgumentOwnershipKind::Value
                            if self.expression_is_this(receiver.expression())? =>
                        {
                            ExpressionUse::Place {
                                parameter_span: contract.declaration_span(),
                            }
                        }
                        UnitCallArgumentOwnershipKind::Value => ExpressionUse::Consume {
                            parameter_span: contract.declaration_span(),
                        },
                        UnitCallArgumentOwnershipKind::SharedLoan
                        | UnitCallArgumentOwnershipKind::ExclusiveLoan => ExpressionUse::Place {
                            parameter_span: contract.declaration_span(),
                        },
                    };
                    let previous = self.allowed_borrow_call;
                    let range = (contract.kind() == UnitCallArgumentOwnershipKind::SharedLoan)
                        .then(|| {
                            crate::ownership_checking::borrow_result::borrow_result_call(
                                self.parsed,
                                receiver.expression(),
                                |actual| self.range_expression_is_proven(actual),
                            )
                        })
                        .flatten();
                    if let Some(actual) = range {
                        self.allowed_borrow_call = Some(actual);
                    }
                    let loan_start = self.loans.len();
                    let checked = if consume {
                        self.check_map_consume_receiver(receiver.expression(), state)
                            .map(|(flows, admitted)| {
                                receiver_admitted = admitted;
                                flows
                            })
                    } else {
                        self.check_expression(receiver.expression(), state, usage)
                    };
                    self.allowed_borrow_call = previous;
                    let mut flows = checked?;
                    if let Some(actual) = range
                        && self.diagnostics.len() == diagnostic_count
                        && flows.next.is_some()
                        && let Some(handoff) = self.record_range_use(
                            actual,
                            crate::ownership_checking::RangeUseSite::Call(call),
                            loan_start,
                        )
                    {
                        handoff.continue_to(super::ActiveLoanOwner::Call(call), &mut flows);
                    }
                    flows
                }
                crate::type_checking::UnitCallReceiverOrigin::ImplicitThis(_) => Flows::next(state),
            }
        } else {
            let site = arguments
                .is_empty()
                .then(|| self.computed_call_site(call, callee))
                .flatten();
            let (flows, site) = self.check_computed_callee(site, callee, state)?;
            computed = site;
            flows
        };
        let mut normal_member = None;
        if receiver_admitted
            && self.diagnostics.len() == diagnostic_count
            && let (Some(contract), Some(next)) = (receiver_contract, flows.next.as_mut())
        {
            let first_receiver = self.receiver_facts.len();
            self.apply_receiver_contract(contract, next)?;
            normal_member = self.normal_member_receiver(id, arguments, first_receiver, next);
        }
        if let Some(operand) = receiver_expression.or(receiver_contract.is_none().then_some(callee))
        {
            self.hold_call_closure(call, operand, receiver_contract.is_none(), &mut flows)?;
        }
        for (index, argument) in arguments.iter().enumerate() {
            let contract = contracts.get(index).copied();
            if let Some(contract) = contract
                && contract.argument() != self.unit_expression(argument.value)
            {
                return Err(OwnershipCheckingError::InvalidUnitCallArgument {
                    source_unit: self.source_unit.index(),
                    expression: id.index(),
                    argument: index,
                });
            }
            let copy_to_nullable =
                contract.is_some_and(|contract| self.copy_to_nullable_borrow(contract));
            let usage = match contract.map(UnitCallArgumentOwnershipContract::kind) {
                Some(UnitCallArgumentOwnershipKind::SharedLoan) if copy_to_nullable => {
                    ExpressionUse::Read
                }
                Some(UnitCallArgumentOwnershipKind::Value) => ExpressionUse::Consume {
                    parameter_span: contract.and_then(|contract| contract.parameter_span()),
                },
                Some(
                    UnitCallArgumentOwnershipKind::SharedLoan
                    | UnitCallArgumentOwnershipKind::ExclusiveLoan,
                ) => ExpressionUse::Place {
                    parameter_span: contract.and_then(|contract| contract.parameter_span()),
                },
                None => ExpressionUse::Read,
            };
            let diagnostic_count = self.diagnostics.len();
            let escaping = contract.is_some_and(|contract| {
                contract.kind() == UnitCallArgumentOwnershipKind::Value
                    && !contract.crosses_thread()
            });
            if escaping && let Some(next) = flows.next.as_ref() {
                self.reject_borrowed_closure_escape(argument.value, next)?;
            }
            let previous = self.allowed_borrow_call;
            let range = contract
                .filter(|c| {
                    c.kind() == UnitCallArgumentOwnershipKind::SharedLoan && !c.crosses_thread()
                })
                .and_then(|_| {
                    crate::ownership_checking::borrow_result::borrow_result_call(
                        self.parsed,
                        argument.value,
                        |actual| self.range_expression_is_proven(actual),
                    )
                });
            let borrow_call = contract
                .filter(|contract| {
                    contract.kind() == UnitCallArgumentOwnershipKind::SharedLoan
                        && !contract.crosses_thread()
                })
                .and_then(|contract| {
                    self.borrow_call_argument(
                        id,
                        argument.value,
                        contract.parameter_type(),
                        normal_member.is_some(),
                    )
                });
            let inline_source = self.inline_range_argument(id, argument.value);
            let loan_start = self.loans.len();
            let previous_inline = range
                .and_then(|carrier| self.inline_range_scope(id, argument.value, carrier))
                .map(|scope| self.inline_range.replace(scope));
            if inline_source {
                self.allowed_borrow_call = Some(argument.value);
            } else if let Some((expression, _)) = borrow_call {
                self.allowed_borrow_call = Some(expression);
            } else if let Some(actual) = range {
                self.allowed_borrow_call = Some(actual);
            }
            let escaping_elvis = escaping && {
                let mut actual = argument.value;
                loop {
                    match self.parsed.ast().expressions().get(actual)?.payload() {
                        Expression::Group { expression } => actual = *expression,
                        Expression::Binary {
                            operator: crate::parser::BinaryOperator::Elvis,
                            ..
                        } => break true,
                        _ => break false,
                    }
                }
            };
            if escaping_elvis && self.diagnostics.len() == diagnostic_count {
                if let Some(next) = flows.next.take() {
                    flows.merge(self.check_escaping_expression(argument.value, next, usage)?);
                }
            } else {
                let member_guard =
                    guarded
                        .filter(|guard| guard.control == argument.value)
                        .map(|guard| {
                            (
                                self.unit_expression(guard.control),
                                self.unit_expression(guard.condition),
                            )
                        });
                let pair_guard = pending_pair
                    .as_ref()
                    .and_then(|pair| pair.guard_for(argument.value));
                let mixed_guard = pending_mixed
                    .as_ref()
                    .and_then(|mixed| mixed.guard_for(argument.value));
                if let Some((control, condition)) = member_guard.or(pair_guard).or(mixed_guard) {
                    let actual = self.with_exact_guard(control, condition, |checker| {
                        checker.chain_expression(flows, argument.value, usage)
                    });
                    self.allowed_borrow_call = previous;
                    let (next, proof) = actual?;
                    flows = next;
                    if member_guard.is_some() {
                        observed_guard = proof
                            .filter(|proof| proof.proves(condition))
                            .map(|_| condition);
                    } else if let Some(pair) = pending_pair.as_mut() {
                        pair.proof = proof;
                    } else if let Some(mixed) = pending_mixed.as_mut() {
                        mixed.proof = proof;
                    }
                } else {
                    flows = self.chain_expression(flows, argument.value, usage)?;
                }
            }
            self.allowed_borrow_call = previous;
            let mut pending_range_member = None;
            if let Some(actual) = range
                && self.diagnostics.len() == diagnostic_count
                && flows.next.is_some()
            {
                let site = crate::ownership_checking::RangeUseSite::Call(call);
                if self.requires_private_range_member(call, index, actual)
                    || pending_mixed
                        .as_ref()
                        .is_some_and(|mixed| mixed.stage_right(self, index, actual))
                {
                    if let Some((row, handoff)) = self.stage_range_use(actual, site, loan_start) {
                        handoff.continue_to(super::ActiveLoanOwner::Call(call), &mut flows);
                        pending_range_member = Some(
                            super::range_construction::PendingRangeMember::new(row, loan_start),
                        );
                    } else {
                        self.emit_borrow_binding_diagnostic(
                            crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                            "paired Range argument has no exact current source use",
                            argument.span,
                        )?;
                    }
                } else if let Some(handoff) = self.record_range_use(actual, site, loan_start) {
                    handoff.continue_to(super::ActiveLoanOwner::Call(call), &mut flows);
                }
            }
            if let Some(previous) = previous_inline {
                self.inline_range = previous;
            }
            if inline_source && self.diagnostics.len() == diagnostic_count {
                self.record_inline_range_source(id, argument.value, loan_start, &mut flows)?;
            }
            if self.diagnostics.len() == diagnostic_count
                && let Some((expression, copies)) = borrow_call
            {
                if (guarded.is_some() || pending_mixed.is_some()) && index == 0 {
                    staged_use = self.stage_borrow_call_use(
                        id,
                        argument.value,
                        expression,
                        copies,
                        loan_start,
                        &mut flows,
                    )?;
                } else {
                    self.record_borrow_call_use(
                        id,
                        argument.value,
                        expression,
                        copies,
                        loan_start,
                        &mut flows,
                    )?;
                }
            }
            let operand = self.unit_expression(argument.value);
            if self.is_nothing_expression(operand) {
                flows.next = None;
                continue;
            }
            if flows.next.is_some() {
                self.completed_arguments.insert(operand);
            }
            if self.diagnostics.len() == diagnostic_count
                && let (Some(contract), Some(next)) = (contract, flows.next.as_mut())
            {
                if contract.crosses_thread() {
                    self.check_cross_thread_delivery(argument.value, next)?;
                } else if escaping {
                    self.reject_borrowed_closure_escape(argument.value, next)?;
                    if self.diagnostics.len() == diagnostic_count {
                        self.reject_result_escape_witness(argument.value, next)?;
                    }
                }
                if self.diagnostics.len() == diagnostic_count {
                    #[cfg(any(test, feature = "loan-observation-test-support"))]
                    let acquired = self.research_body_acquiring(id, argument.value, next);
                    if let Some(member) = pending_range_member {
                        self.acquire_pending_range_member(
                            contract,
                            copy_to_nullable,
                            next,
                            member,
                            pending_pair.as_mut(),
                            pending_mixed.as_mut(),
                            index,
                        )?;
                    } else if let Some(staged) = staged_use.as_ref().filter(|_| index == 0) {
                        self.apply_contract_with_member_child(
                            contract,
                            copy_to_nullable,
                            next,
                            Some(staged),
                        )?;
                    } else {
                        self.apply_contract(contract, copy_to_nullable, next)?;
                    }
                    if self.diagnostics.len() == diagnostic_count {
                        self.capture_conditional_left(call, loan_start, index);
                    }
                    if self.diagnostics.len() == diagnostic_count
                        && let (Some(receiver), Some((_, false))) =
                            (normal_member.take(), borrow_call)
                    {
                        if self
                            .imported_member_return_candidate(id, argument.value)
                            .is_some()
                            && !self.accepts_imported_member_prefix(
                                id,
                                argument.value,
                                &receiver,
                                loan_start,
                                next,
                            )
                        {
                            self.emit_borrow_binding_diagnostic(
                                crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                                "member argument return prefix has no exact live transport",
                                contract.argument_span(),
                            )?;
                        } else if guarded.is_some() && index == 0 {
                            staged_receiver = Some(receiver);
                        } else {
                            self.normal_member_receivers
                                .entry((call, operand))
                                .and_modify(|previous| *previous = None)
                                .or_insert(Some(receiver));
                        }
                    }
                    #[cfg(any(test, feature = "loan-observation-test-support"))]
                    self.research_body_acquired(acquired, Some(next));
                }
            }
            self.hold_call_closure(call, argument.value, false, &mut flows)?;
        }
        if let Some(next) = flows.next.as_mut() {
            self.activate_receiver(call, next)?;
        }
        if self.diagnostics.len() == diagnostic_count
            && let Some(next) = flows.next.as_ref()
        {
            self.record_ownership_primitive(id, arguments, next)?;
        }
        let source_origin = (self.allowed_borrow_call == Some(id))
            .then(|| self.borrowed_call_source(id))
            .flatten()
            .and_then(|argument| {
                let argument = self.unit_expression(argument);
                self.loans
                    .iter()
                    .find(|fact| fact.call() == call && fact.argument() == argument)
                    .map(|fact| fact.begin_span())
            });
        let inline_upstream = self.inline_range_loan(id).map(|loan| loan.begin);
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        let consumer_return = self.research_prepare_consumer(id, &flows);
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        let body_return = self.research_body_prepare_return(id, &flows);
        let no_carry_return = self.no_carry_prepare(id, &flows);
        self.finish_callback_prefix(
            call,
            prior_callback,
            &flows,
            self.diagnostics.len() == diagnostic_count,
        );
        // Only a completed call can deliver a borrowed result. Prefix jumps never
        // create that result, even when another branch of the same operand completes.
        for (flow, completes) in flows.tagged_states_mut() {
            if let Some(state) = flow {
                let alias_view = completes
                    .then(|| self.alias_view_at_dispatch(call, state))
                    .flatten();
                #[cfg(test)]
                let before = super::tests::borrow_binding_origin_probe::before(
                    &state.loans,
                    super::ActiveLoanOwner::Call(call),
                );
                let nested_upstream = completes
                    .then(|| self.capture_nested_return_upstream(call, state))
                    .flatten();
                state.loans.retain(|loan| {
                    loan.owner != super::ActiveLoanOwner::Call(call)
                        || completes
                            && (source_origin == Some(loan.origin)
                                || inline_upstream == Some(loan.origin)
                                || nested_upstream == Some(loan.origin))
                });
                if completes {
                    self.close_alias_view(call, alias_view, state);
                }
                #[cfg(test)]
                if completes {
                    super::tests::borrow_binding_origin_probe::after_call(before, &state.loans);
                }
            }
        }
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        let consumer_return = self.research_release_consumer(consumer_return, &flows);
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        let body_return = self.research_body_release_return(body_return, &flows);
        let no_carry_return = self.no_carry_released(no_carry_return, &flows);
        for expression in receiver_expression
            .into_iter()
            .chain(receiver_contract.is_none().then_some(callee))
            .chain(arguments.iter().map(|argument| argument.value))
        {
            self.release_last_closure_use(expression, &mut flows)?;
        }
        #[cfg(test)]
        let before = super::tests::selected_capture_probe::call_input(&flows);
        self.finish_named_callable_prefix(
            call,
            prior_named,
            &flows,
            self.diagnostics.len() == diagnostic_count,
        );
        let computed = computed.filter(|_| self.diagnostics.len() == diagnostic_count);
        self.finish_call_closures(call, &mut flows, computed.as_ref());
        #[cfg(test)]
        super::tests::selected_capture_probe::call_return(call, before, &flows);
        let mut guard_rejected = false;
        if let Some(mixed) = pending_mixed {
            guard_rejected |= !mixed.settle(
                self,
                staged_use.take(),
                arguments,
                flows.next.is_some(),
                diagnostic_count,
            )?;
        }
        if let Some((loan_start, receiver_start, delivery_start)) = rewind {
            let first = self.unit_expression(arguments[0].value);
            if self.diagnostics.len() == diagnostic_count
                && flows.next.is_some()
                && let (Some(staged), Some(receiver), Some(condition)) =
                    (staged_use, staged_receiver, observed_guard)
                && !self.normal_member_receivers.contains_key(&(call, first))
                && !self.return_borrow_candidates.contains_key(&(call, first))
                && !self.member_return_guards.contains_key(&(call, first))
            {
                staged.publish(self);
                self.normal_member_receivers
                    .insert((call, first), Some(receiver));
                self.member_return_guards.insert((call, first), condition);
            } else {
                guard_rejected = true;
                // This exact frame has only the member call and the immediately
                // nested producer; no unrelated callback or sibling is replayed.
                self.entered_calls.remove(&call);
                self.entered_calls.remove(&first);
                self.call_dispatch.remove(&first);
                for argument in arguments {
                    self.completed_arguments
                        .remove(&self.unit_expression(argument.value));
                }
                if let Some(source) = self.borrowed_call_source(first.expression()) {
                    self.completed_arguments
                        .remove(&self.unit_expression(source));
                }
                self.loans.truncate(loan_start);
                #[cfg(feature = "d10-catalog-experiment")]
                self.loan_producers.rollback(loan_start);
                self.receiver_facts.truncate(receiver_start);
                self.value_deliveries.truncate(delivery_start);
                if self.diagnostics.len() == diagnostic_count {
                    let span = self
                        .parsed
                        .ast()
                        .expressions()
                        .get(first.expression())?
                        .span();
                    self.emit_borrow_binding_diagnostic(
                        crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                        "member guard custody is not proven on both exits",
                        span,
                    )?;
                }
            }
        }
        if let Some(pair) = pending_pair {
            guard_rejected |=
                !pair.settle(self, arguments, flows.next.is_some(), diagnostic_count)?;
        }
        if !guard_rejected {
            *self.call_dispatch.entry(call).or_default() |= flows.next.is_some();
        }
        if self.is_nothing_expression(call) {
            flows.next = None;
        }
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        self.research_complete_consumer(consumer_return, &flows);
        #[cfg(any(test, feature = "loan-observation-test-support"))]
        self.research_body_complete_return(body_return, &flows);
        self.no_carry_complete(no_carry_return, &flows);
        Ok(flows)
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
