//! The closure family in the refined CFG (SPEC-0364, SPEC-0365, SPEC-0370, ADR-0034):
//! lambda thunk bodies, local callable bindings, calls through callable views or local
//! callables, and Borrow String/field loans in closure bodies.
mod direct_owned_field;
mod entry_narrowing;
mod invoke;
mod loans;
mod result_auxiliary;
mod stored_function;

use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode, UnitDropPoint},
    parser::Expression,
    source::Span,
    type_checking::{
        BuiltinType, Copyability, NominalKind, UnitAggregateProjectionKind, UnitExpressionId,
        UnitTypeId, UnitTypeKind,
    },
};

use super::{Builder, Lowered};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityId, EntityType, LoanKind, SsaTypeId},
    refine::{
        RefineBody, RefineThunk,
        body::{ROp, Slot},
    },
};

/// Materialize an already-authorized Copy capture. Borrowed sources need a
/// read; an existing Value slot is used without consuming its binding.
pub(super) fn copy_capture_operand(
    borrowed: Option<Slot>,
    bound: Option<Slot>,
    ty: SsaTypeId,
    span: Span,
    read: impl FnOnce(ROp, EntityType, Span) -> Result<Slot, LoweringError>,
) -> Result<Slot, LoweringError> {
    match borrowed {
        Some(loan) => read(ROp::ReadLoan { loan }, EntityType::Value(ty), span),
        None => bound.ok_or_else(|| error(LoweringErrorKind::MissingFact, span)),
    }
}

pub(super) type LentArgument = (Slot, Vec<Slot>, Option<ExpressionId>);
pub(super) type ProjectionLoan = (Slot, Vec<Slot>, Vec<ExpressionId>);

pub(super) enum PreparedCallee {
    DirectCaptureWorker,
    View(Slot),
    /// `Result` 载荷或闭包环境中的函数值，只在本次调用期间借出（SPEC-1383、SPEC-1567）。
    Lent {
        view: Slot,
        loans: Vec<Slot>,
        reads: Vec<ExpressionId>,
    },
    Value {
        callable: Slot,
        consumed_callee: Option<ExpressionId>,
    },
}

impl Builder<'_, '_> {
    /// A result call uses the shared ABI and retains any reborrow it created.
    pub(super) fn shared_result_call_operand(
        &mut self,
        source: Slot,
        expression: ExpressionId,
        span: Span,
    ) -> Result<LentArgument, LoweringError> {
        let operand = self.shared_operand(super::field::OwnerLoan::unscoped(source), span)?;
        let created = operand.scoped.then_some(operand.loan).into_iter().collect();
        Ok((operand.loan, created, Some(expression)))
    }

    pub(super) fn lower_nested_borrow_argument(
        &mut self,
        call: lang_frontend::type_checking::UnitExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
        span: Span,
    ) -> Result<Option<(Slot, Vec<Slot>)>, LoweringError> {
        let argument_id = self.unit(argument);
        let Some(fact) = self.inputs.synchronous_borrow_use(call, argument_id) else {
            return Ok(None);
        };
        let actual = self.ungrouped_expr(argument)?;
        let source = fact.source_loan();
        let copies = fact.end_point() == UnitDropPoint::AfterExpression(argument_id);
        if fact.expression() != self.unit(actual)
            || (!copies && fact.end_point() != UnitDropPoint::CallReturn(call))
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        if !copies {
            let controls =
                self.proved_early_consumer_return(source, call, argument_id, fact.origin(), span)?;
            let controls = controls.or_else(|| {
                self.inputs.scoped_between_operand_left_controls(
                    call,
                    argument_id,
                    source,
                    fact.origin(),
                )
            });

            self.body
                .loan_plans
                .enter(call, argument_id, source, &self.bindings, span)?;
            return self.lower_result_call(actual, source, span, None, None, controls.as_ref());
        }

        let payload = self.expression_type(argument)?;
        let parameter = self.c(parameter);
        if self.copyability_of(payload) != Copyability::Copyable
            || !matches!(self.inputs.typed.types().get(parameter), Some(UnitTypeKind::Nullable(inner)) if *inner == payload)
            || !self.inputs.has_shared_argument_temporary(call, argument_id)
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let Some((loan, source_loans)) =
            self.lower_result_call(actual, source, span, None, None, None)?
        else {
            return Ok(None);
        };
        let value = self.value(
            ROp::ReadLoan { loan },
            EntityType::Value(self.ssa_type(payload, span)?),
            span,
        )?;
        self.end_short_call_loan(loan, span)?;
        for loan in source_loans.into_iter().rev() {
            self.end_short_call_loan(loan, span)?;
        }
        self.drops(UnitDropPoint::AfterExpression(argument_id))?;

        let owner = self.adapt(value, argument, parameter)?;
        let target = self.ssa_type(parameter, span)?;
        let place = self.value(ROp::RootPlace { owner }, EntityType::Place(target), span)?;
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
        Ok(Some((loan, Vec::new())))
    }

    pub(super) fn lower_temporary_field_argument(
        &mut self,
        call: UnitExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
        span: Span,
    ) -> Result<Option<(Slot, Vec<Slot>)>, LoweringError> {
        let parameter = self.c(parameter);
        let Some((_, copied)) = self
            .inputs
            .temporary_field_argument(call, argument, parameter)
        else {
            return Ok(None);
        };
        let mut loans = Vec::new();
        let field = self
            .clone_field_loan(argument, &mut loans, span)?
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        if !copied {
            let lent = self.expression_type(argument)?;
            let field = self.widen_lent_view(field, lent, parameter, &mut loans, span)?;
            return Ok(Some((field, loans)));
        }
        let payload = self.ssa_type(self.expression_type(argument)?, span)?;
        let value = self.value(
            ROp::ReadLoan { loan: field },
            EntityType::Value(payload),
            span,
        )?;
        for loan in loans.into_iter().rev() {
            self.end_short_call_loan(loan, span)?;
        }
        let owner = self.adapt_borrowed(value, argument, parameter)?;
        let loan = self.lend(owner, LoanKind::Shared, span)?.loan;
        Ok(Some((loan, vec![loan])))
    }

    /// A borrowed binding can be reborrowed directly only when its storage matches the ABI.
    pub(super) fn reborrow_call_argument(
        &mut self,
        call: ExpressionId,
        operand: ExpressionId,
        parameter: UnitTypeId,
    ) -> Result<Option<Slot>, LoweringError> {
        let root = self.ungrouped_expr(operand)?;
        let (payload, root_span) = self.node(root)?;
        let source = match payload {
            Expression::Name => self
                .reference(root_span)
                .ok()
                .and_then(|symbol| self.borrowed.get(&symbol).copied()),
            Expression::This => match self.reference(root_span) {
                Ok(symbol) => self.borrowed.get(&symbol).copied(),
                Err(_) => self.receiver,
            },
            _ => None,
        };
        let Some(source) = source else {
            return Ok(None);
        };
        let span = self.span(operand);
        let EntityType::Loan { target, .. } = self.body.slots[source.0] else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        if target == self.ssa_type(self.c(parameter), span)? {
            return self
                .value(
                    ROp::SharedReborrow { source },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target,
                    },
                    span,
                )
                .map(Some);
        }
        let operand_id = self.unit(operand);
        if let Some(fact) = self.inputs.typed.non_null_use(self.unit(root))
            && self.copyability_of(fact.narrowed_type()) == Copyability::Copyable
            && self.narrowed_value(fact.symbol()).is_some()
        {
            // The original loan targets the wrapper. Borrow the copied payload instead.
            return Ok(None);
        }
        if self.copyability_of(self.expression_type(operand)?) == Copyability::Copyable
            && self
                .inputs
                .has_shared_argument_temporary(self.unit(call), operand_id)
        {
            // The ordinary argument path reads through the source loan before wrapping the copy.
            Ok(None)
        } else {
            Err(error(LoweringErrorKind::MissingFact, span))
        }
    }

    /// Binds a lambda thunk's optional borrowed environment, capture projections, and
    /// explicit parameters on entry.
    pub(super) fn bind_thunk_entry(
        &mut self,
        thunk: &RefineThunk,
        entities: &[EntityId],
    ) -> Result<(), LoweringError> {
        if let Some(call) = thunk.direct_capture_call {
            return self.bind_direct_capture_entry(thunk, call, entities);
        }
        let env_count = usize::from(thunk.environment.is_some());
        if entities.len() != env_count + self.inputs.parameters.len() {
            return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
        }
        let (env_entities, parameter_entities) = entities.split_at(env_count);
        if let (Some(environment), [EntityId::Loan(_)]) = (thunk.environment, env_entities) {
            let env_slot = self.body.slot(EntityType::Loan {
                kind: LoanKind::Shared,
                target: environment,
            });
            self.body.parameters.push(env_slot);
            for (field, capture) in thunk.captures.iter().enumerate() {
                if self.project_capture_slot(env_slot, field, capture)? {
                    continue;
                }
                // The remaining captures follow only shared reference storage. Do not
                // turn a writable capture into a read-only loan by accident.
                if !matches!(
                    (capture.mode, capture.borrow_kind),
                    (
                        ClosureCaptureMode::Shared,
                        Some(lang_frontend::ownership_checking::LoanKind::Shared)
                    ) | (ClosureCaptureMode::Owned, None)
                ) {
                    return Err(error(LoweringErrorKind::UnsupportedNode, capture.span));
                }
                let parent = self.value(
                    ROp::SharedFieldLoan {
                        base: env_slot,
                        field,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: capture.storage,
                    },
                    capture.span,
                )?;
                self.capture_loans.push(parent);
                if capture.mode == ClosureCaptureMode::Shared {
                    let target = capture.target;
                    let child = self.value(
                        ROp::SharedReferenceFollow { source: parent },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target,
                        },
                        capture.span,
                    )?;
                    self.capture_loans.push(child);
                    if self.inputs.is_receiver_capture(capture.symbol) {
                        self.receiver = Some(child);
                    } else {
                        self.borrowed.insert(capture.symbol, child);
                    }
                } else {
                    self.borrowed.insert(capture.symbol, parent);
                }
            }
        } else if thunk.environment.is_some() {
            return Err(error(LoweringErrorKind::InvalidModel, self.inputs.span));
        }
        self.bind_parameters(parameter_entities, &[])?;
        self.narrow_captures(thunk)?;
        self.drops(UnitDropPoint::LambdaEntry(thunk.expression))
    }

    /// Bind caller-owned loans directly. These are entry loans and must not
    /// be ended here, unlike projections created inside a conventional thunk.
    fn bind_direct_capture_entry(
        &mut self,
        thunk: &RefineThunk,
        call: UnitExpressionId,
        entities: &[EntityId],
    ) -> Result<(), LoweringError> {
        use lang_frontend::ownership_checking::LoanKind as CheckedLoanKind;

        let missing = || error(LoweringErrorKind::MissingFact, self.inputs.span);
        let invalid = || error(LoweringErrorKind::InvalidModel, self.inputs.span);
        let receipt = self
            .inputs
            .source_plan
            .direct_capture_custody(self.inputs.source_token, call, thunk.expression)
            .ok_or_else(missing)?;
        if thunk.environment.is_some()
            || thunk.enclosing.is_some()
            || self.inputs.function_item.is_some()
            || self.inputs.receiver.is_some()
            || thunk.expression.source_unit() != self.inputs.source_unit
            || thunk.captures.len() != receipt.capture_order.len()
            || entities.len() != thunk.captures.len() + self.inputs.parameters.len()
        {
            return Err(invalid());
        }
        let (entry_loans, parameter_entities) = entities.split_at(thunk.captures.len());
        for ((capture, &expected), &entity) in thunk
            .captures
            .iter()
            .zip(&receipt.capture_order)
            .zip(entry_loans)
        {
            if capture.symbol != expected
                || self.inputs.parameters.contains(&expected)
                || !matches!(entity, EntityId::Loan(_))
                || capture.mode != ClosureCaptureMode::Shared
                || capture.borrow_kind != receipt.captures.get(&expected).copied()
                || capture.captured_view
                || capture.callable_view.is_some()
                || capture.storage != capture.target
                || self.symbol_type(expected) != Some(capture.ty)
                || self.ssa_type(capture.ty, capture.span)? != capture.target
                || !crate::ssa::capture_slot::stores_in_slot(
                    |ty| self.types.ssa_types.get(ty.index()),
                    capture.target,
                )
            {
                return Err(error(LoweringErrorKind::InvalidModel, capture.span));
            }
            let kind = match capture.borrow_kind {
                Some(CheckedLoanKind::Shared) => LoanKind::Shared,
                Some(CheckedLoanKind::Exclusive) => LoanKind::Exclusive,
                None => return Err(error(LoweringErrorKind::InvalidModel, capture.span)),
            };
            let slot = self.body.slot(EntityType::Loan {
                kind,
                target: capture.target,
            });
            self.body.parameters.push(slot);
            if self.borrowed.insert(expected, slot).is_some() {
                return Err(error(LoweringErrorKind::InvalidModel, capture.span));
            }
        }
        self.bind_parameters(parameter_entities, &[])?;
        self.narrow_captures(thunk)?;
        self.drops(UnitDropPoint::LambdaEntry(thunk.expression))
    }

    /// Lowers a lambda thunk's body statement and emits its fallthrough return.
    pub(super) fn lower_thunk_body(
        &mut self,
        thunk: &RefineThunk,
        unit_return: bool,
    ) -> Result<(), LoweringError> {
        let lowered = self.statement(thunk.body)?;
        if lowered == Lowered::Diverged {
            return Ok(());
        }
        if unit_return {
            return self.finish_return(None, true, self.inputs.span);
        }
        let Lowered::Value(value) = lowered else {
            return Err(error(LoweringErrorKind::MissingFact, self.inputs.span));
        };
        let tail = thunk
            .result
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, self.inputs.span))?;
        let value = self.adapt(value, tail, self.inputs.return_type)?;
        self.deliver(tail);
        self.finish_return(Some(value), false, self.inputs.span)
    }

    pub(super) fn expression_ssa_type(
        &self,
        expression: ExpressionId,
        ty: UnitTypeId,
        span: Span,
    ) -> Result<SsaTypeId, LoweringError> {
        if matches!(
            self.inputs.typed.types().get(ty),
            Some(UnitTypeKind::Function { .. })
        ) {
            return self
                .callable_ssa_type(expression)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span));
        }
        self.ssa_type(ty, span)
    }

    fn callable_ssa_type(&self, expression: ExpressionId) -> Option<SsaTypeId> {
        let mut root = expression;
        while let Ok((Expression::Group { expression: inner }, _)) = self.node(root) {
            root = inner;
        }
        if let Some(stored) = self.stored_function_read(root) {
            return Some(stored);
        }
        let (payload, span) = self.node(root).ok()?;
        match payload {
            Expression::Lambda { .. } => self
                .inputs
                .callables
                .get(&self.unit(root))
                .map(|callable| callable.callable),
            Expression::Name | Expression::CallableReference { receiver: None, .. } => {
                if matches!(payload, Expression::Name)
                    && let Ok(symbol) = self.reference(span)
                    && let Some(&slot) = self.bindings.get(&symbol)
                    && let EntityType::Value(ssa_ty) = self.body.slots[slot.0]
                {
                    return Some(ssa_ty);
                }
                if let Some(fact) = self.inputs.owned.callable_origin(self.unit(root))
                    && let lang_frontend::ownership_checking::UnitCallableOrigin::KnownFunction(
                        target,
                    ) = fact.origin()
                {
                    return self.inputs.known_functions.get(&target).map(|(_, ty)| *ty);
                }
                None
            }
            Expression::Call { .. } => self
                .inputs
                .source_plan
                .call_site(self.inputs.source_token, self.unit(root))
                .and_then(|site| self.inputs.function_ids.get(site.key()))
                .and_then(|callee| self.inputs.callable_returns.get(callee).copied()),
            Expression::If {
                then_branch,
                else_branch,
                ..
            } => self
                .callable_branch_tail(then_branch)
                .and_then(|tail| self.callable_ssa_type(tail))
                .or_else(|| {
                    else_branch
                        .and_then(|branch| self.callable_branch_tail(branch))
                        .and_then(|tail| self.callable_ssa_type(tail))
                }),
            Expression::When { entries, .. } => entries.iter().find_map(|entry| {
                self.callable_branch_tail(entry.body)
                    .and_then(|tail| self.callable_ssa_type(tail))
            }),
            _ => None,
        }
    }

    fn callable_branch_tail(
        &self,
        statement: lang_frontend::ast::StatementId,
    ) -> Option<ExpressionId> {
        let node = self.inputs.parsed.ast().statements().get(statement).ok()?;
        match node.payload() {
            lang_frontend::parser::Statement::Expression { expression } => Some(*expression),
            lang_frontend::parser::Statement::Block { elements }
            | lang_frontend::parser::Statement::ControlBody { elements } => {
                let last = *elements.last()?;
                match self
                    .inputs
                    .parsed
                    .ast()
                    .statements()
                    .get(last)
                    .ok()?
                    .payload()
                {
                    lang_frontend::parser::Statement::Expression { expression } => {
                        Some(*expression)
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Facts inside a nested lambda body belong to its thunk, not to this body.
    pub(super) fn inside_lambda(&self, origin: Span) -> bool {
        let current = match &self.inputs.body {
            RefineBody::Lambda(thunk) => Some(thunk.expression),
            _ => None,
        };
        let scope = self.inputs.scope_span();
        self.inputs.formed_lambdas().any(|lambda| {
            Some(lambda) != current
                && self
                    .inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(lambda.expression())
                    .is_ok_and(|node| {
                        let span = node.span();
                        scope.is_none_or(|outer| {
                            outer != span
                                && outer.source_id() == span.source_id()
                                && outer.start() <= span.start()
                                && span.end() <= outer.end()
                        }) && origin != span
                            && origin.source_id() == span.source_id()
                            && span.start() <= origin.start()
                            && origin.end() <= span.end()
                    })
        })
    }

    /// The view argument for a Borrow function parameter whose view target is `view`, the
    /// loans to end after the call (in creation order), and any named expression to drop-check.
    pub(super) fn callable_argument(
        &mut self,
        value: ExpressionId,
        view: SsaTypeId,
        span: Span,
    ) -> Result<LentArgument, LoweringError> {
        let mut root = value;
        while let (Expression::Group { expression: inner }, _) = self.node(root)? {
            root = inner;
        }
        let view_loan = EntityType::Loan {
            kind: LoanKind::Shared,
            target: view,
        };
        let (payload, root_span) = self.node(root)?;
        if let Some((lent, loans, reads)) = self.lend_stored_function(root, span)? {
            // 载荷投影只经过一个具名 owner。
            return Ok((lent, loans, reads.first().copied()));
        }
        if let Expression::Name = payload {
            if let Some((owner, callable)) = self.form_known_function(root, root_span)? {
                let place = self.value(
                    ROp::RootPlace { owner },
                    EntityType::Place(callable),
                    root_span,
                )?;
                let loan = self.value(
                    ROp::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: callable,
                    },
                    root_span,
                )?;
                let lent = self.value(ROp::CallableViewOf { source: loan }, view_loan, span)?;
                return Ok((lent, vec![loan, lent], None));
            }
            let symbol = self.reference(root_span)?;
            if let Some(&source) = self.borrowed.get(&symbol) {
                // A view parameter is passed on as a call-scoped re-borrow of the view.
                let forwarded = self.value(ROp::SharedReborrow { source }, view_loan, root_span)?;
                return Ok((forwarded, vec![forwarded], Some(value)));
            }
            let owner = *self
                .bindings
                .get(&symbol)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, root_span))?;
            let EntityType::Value(callable) = self.body.slots[owner.0] else {
                return Err(error(LoweringErrorKind::InvalidModel, root_span));
            };
            let (lent, loan) = self.lend_callable_owner(owner, callable, view, root_span, span)?;
            return Ok((lent, vec![loan, lent], Some(value)));
        }
        let (owner, callable, read_arg) = if matches!(payload, Expression::Lambda { .. }) {
            let owner = self.form_callable(root, root_span)?;
            if value != root {
                // Exit drops refer to the original argument, including any parentheses.
                self.register_temporary(value, owner)?;
            }
            let callable = self
                .inputs
                .callables
                .get(&self.unit(root))
                .map(|callable| callable.callable)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, root_span))?;
            (owner, callable, None)
        } else {
            let Lowered::Value(owner) = self.expression_inner(root)? else {
                return Err(error(LoweringErrorKind::InvalidModel, root_span));
            };
            self.register_temporary(value, owner)?;
            let EntityType::Value(callable) = self.body.slots[owner.0] else {
                return Err(error(LoweringErrorKind::InvalidModel, root_span));
            };
            (owner, callable, Some(value))
        };
        let (lent, loan) = self.lend_callable_owner(owner, callable, view, root_span, span)?;
        Ok((lent, vec![loan, lent], read_arg))
    }

    /// Borrow the already-formed concrete environment without recreating or transferring it.
    pub(super) fn lend_callable_owner(
        &mut self,
        owner: Slot,
        callable: SsaTypeId,
        view: SsaTypeId,
        root_span: Span,
        span: Span,
    ) -> Result<(Slot, Slot), LoweringError> {
        if crate::ssa::capture_slot::may_reenter(self.types.ssa_types, callable) {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        let view_loan = EntityType::Loan {
            kind: LoanKind::Shared,
            target: view,
        };
        let place = self.value(
            ROp::RootPlace { owner },
            EntityType::Place(callable),
            root_span,
        )?;
        let loan = self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: callable,
            },
            root_span,
        )?;
        let lent = self.value(ROp::CallableViewOf { source: loan }, view_loan, span)?;
        Ok((lent, loan))
    }

    pub(super) fn form_known_function(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<(Slot, SsaTypeId)>, LoweringError> {
        let mut root = expression;
        while let (Expression::Group { expression: inner }, _) = self.node(root)? {
            root = inner;
        }
        let (payload, root_span) = self.node(root)?;
        if !matches!(
            payload,
            Expression::Name | Expression::CallableReference { receiver: None, .. }
        ) {
            return Ok(None);
        }
        let id = self.unit(root);
        let Some(fact) = self.inputs.owned.callable_origin(id) else {
            return Ok(None);
        };
        let lang_frontend::ownership_checking::UnitCallableOrigin::KnownFunction(target) =
            fact.origin()
        else {
            return Ok(None);
        };
        if matches!(payload, Expression::Name)
            && let Ok(symbol) = self.reference(root_span)
            && (self.borrowed.contains_key(&symbol) || self.bindings.contains_key(&symbol))
        {
            return Ok(None);
        }
        let &(function, callable) = self
            .inputs
            .known_functions
            .get(&target)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, root_span))?;
        let slot = self.value(
            ROp::FunctionAddress { target: function },
            EntityType::Value(callable),
            span,
        )?;
        self.temporaries.insert(id, slot);
        Ok(Some((slot, callable)))
    }

    /// Forms a lambda literal of this instance; the closure temporary's published drop
    /// releases it (and, in SSA, its shared capture loans).
    pub(super) fn form_callable(
        &mut self,
        lambda: ExpressionId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let callable = self
            .inputs
            .callables
            .get(&self.unit(lambda))
            .cloned()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let ty = EntityType::Value(callable.callable);
        let slot = if callable.captures.is_empty() {
            self.value(
                ROp::FunctionAddress {
                    target: callable.thunk,
                },
                ty,
                span,
            )?
        } else {
            let mut captures = Vec::with_capacity(callable.captures.len());
            let mut parents = Vec::new();
            for capture in &callable.captures {
                if let Some(view) = capture.captured_view {
                    if let Some(&outer) = self.borrowed.get(&capture.symbol) {
                        captures.push(self.relay_captured_view(outer, view, span)?);
                        continue;
                    }
                    let source = *self
                        .bindings
                        .get(&capture.symbol)
                        .ok_or_else(|| error(LoweringErrorKind::UnsupportedNode, span))?;
                    // 经外层闭包延长的独占使用权没有不重叠的证明（ADR-0036 决策 3）。
                    let supported = !crate::ssa::capture_slot::holds_exclusive_capture(
                        self.types.ssa_types,
                        capture.ty,
                    );
                    // A sealed private test may observe the actual emitted candidate only.
                    // The normal verifier remains in force and default never opens this gate.
                    #[cfg(test)]
                    let supported = supported
                        || crate::ssa::unit_plan::narrow_writer_wrapper::emission_probe::permit(
                            self.inputs,
                            self.unit(lambda),
                            span,
                            capture,
                            &callable,
                            source.0,
                            self.types.ssa_types,
                        );
                    if !supported {
                        return Err(error(LoweringErrorKind::UnsupportedNode, span));
                    }
                    let (view, loan) =
                        self.lend_callable_owner(source, capture.ty, view, span, span)?;
                    parents.push(loan);
                    captures.push(view);
                } else {
                    captures.push(self.capture_operand(capture, span)?);
                }
            }
            #[cfg(test)]
            let observed = crate::ssa::unit_plan::narrow_writer_wrapper::emission_probe::active()
                .then(|| {
                    let root = callable
                        .captures
                        .first()
                        .and_then(|capture| self.inout_loan(capture.symbol));
                    let initializer = root.and_then(|root| {
                        let mut opens = self
                            .body
                            .blocks
                            .iter()
                            .flat_map(|block| &block.statements)
                            .filter_map(|row| match row.op {
                                ROp::SlotOpen { value } if row.results == [root] => Some(value.0),
                                _ => None,
                            });
                        let first = opens.next()?;
                        opens.next().is_none().then_some(first)
                    });
                    (
                        root.map(|slot| slot.0),
                        initializer,
                        captures.iter().map(|slot| slot.0).collect::<Vec<_>>(),
                        parents.iter().map(|slot| slot.0).collect::<Vec<_>>(),
                    )
                });
            let snapshot =
                self.scoped_snapshots
                    .formation(self.unit(lambda), span, callable.thunk)?;
            let wrapper = self.value(
                ROp::ClosureConstruct {
                    closure: callable.callable,
                    thunk: callable.thunk,
                    captures,
                },
                ty,
                span,
            )?;
            #[cfg(test)]
            if let Some((root, initial, captures, parents)) = observed {
                crate::ssa::unit_plan::narrow_writer_wrapper::emission_probe::formed(
                    self.inputs,
                    self.unit(lambda),
                    &callable,
                    wrapper.0,
                    root,
                    initial,
                    &captures,
                    &parents,
                );
            }
            if let Some(snapshot) = snapshot {
                self.body
                    .scoped_snapshot_formations
                    .insert(wrapper, snapshot);
            }
            if !parents.is_empty() {
                self.view_parents.insert(wrapper, parents);
            }
            wrapper
        };
        self.temporaries.insert(self.unit(lambda), slot);
        Ok(slot)
    }

    /// 外层闭包已捕获的函数值：只读借用的再借出同一个视图，移入环境的先取得视图。
    fn relay_captured_view(
        &mut self,
        outer: Slot,
        view: SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let loan = EntityType::Loan {
            kind: LoanKind::Shared,
            target: view,
        };
        if self.body.slots[outer.0] == loan {
            self.value(ROp::SharedReborrow { source: outer }, loan, span)
        } else {
            self.value(ROp::CallableViewOf { source: outer }, loan, span)
        }
    }

    fn capture_operand(
        &mut self,
        capture: &crate::ssa::refine::RefineCapture,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let symbol = capture.symbol;
        let shared = EntityType::Loan {
            kind: LoanKind::Shared,
            target: capture.ty,
        };
        match (capture.mode, capture.effect) {
            (ClosureCaptureMode::Shared, _) => {
                if capture.borrow_kind != Some(lang_frontend::ownership_checking::LoanKind::Shared)
                {
                    return self.lend_capture_slot(symbol, span);
                }
                let (held, owner) = if self.inputs.is_receiver_capture(symbol) {
                    // `own` 接收者由本体持有，与自有局部一样就地借出。
                    match self.receiver {
                        Some(slot) if matches!(self.body.slots[slot.0], EntityType::Value(_)) => {
                            (None, Some(slot))
                        }
                        receiver => (receiver, None),
                    }
                } else {
                    (
                        self.borrowed.get(&symbol).copied(),
                        self.bindings.get(&symbol).copied(),
                    )
                };
                if let Some(source) = held {
                    self.lends_exclusive |= matches!(
                        self.body.slots[source.0],
                        EntityType::Loan {
                            kind: LoanKind::Exclusive,
                            ..
                        }
                    );
                    return self.value(ROp::SharedReborrow { source }, shared, span);
                }
                let owner = owner.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                let place = self.value(
                    ROp::RootPlace { owner },
                    EntityType::Place(capture.ty),
                    span,
                )?;
                self.value(
                    ROp::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    },
                    shared,
                    span,
                )
            }
            (ClosureCaptureMode::Owned, ClosureCaptureEffect::Copy) => copy_capture_operand(
                self.borrowed.get(&symbol).copied(),
                self.bindings.get(&symbol).copied(),
                capture.ty,
                span,
                |op, ty, span| self.value(op, ty, span),
            ),
            (ClosureCaptureMode::Owned, ClosureCaptureEffect::Move) => {
                // 收窄后的 owner 整体移入环境，条件打开的内值视图必须先结束。
                self.end_views_of(symbol, span)?;
                let owner = self
                    .close_slot(symbol, span)?
                    .or_else(|| self.bindings.get(&symbol).copied());
                self.sync_dead();
                self.dead.insert(symbol);
                owner.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))
            }
            _ => Err(error(LoweringErrorKind::UnsupportedNode, span)),
        }
    }
}
