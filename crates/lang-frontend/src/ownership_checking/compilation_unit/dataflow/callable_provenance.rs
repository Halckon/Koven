//! Source-qualified adapters reuse validated declarations, body types and capture descriptors.

use std::collections::{BTreeMap, BTreeSet};

use super::super::constant::{UnitShortCircuitPlan, UnitShortCircuitRhs};
use super::super::contracts::source_callable_signature;
use super::{Checker, ExpressionUse, Flows, State, closure::CaptureIndex};
use crate::{
    ast::ExpressionId,
    name_resolution::{UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{
        OwnershipCheckingError, UnitCallableOrigin, UnitCallableOriginFact,
        UnitClosureCallableReturnSummary, UnitClosureCaptureDescriptor, UnitClosureCaptureSource,
        UnitPointerCallableReturnOrigin, UnitPointerCallableReturnSummary,
        callable_provenance::{
            InterpolationEvaluations, UnitCallableFacts,
            graph::{Collector, NodeId, ReturnFrame},
        },
    },
    parser::{Expression, NameMarker},
    source::Span,
    type_checking::{
        UnitCallTarget, UnitCallableTarget, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

pub(super) type Collection = Collector<
    UnitExpressionId,
    UnitExpressionId,
    UnitCallableOrigin,
    UnitCallableTarget,
    UnitTypeId,
>;

struct ExpressionFrame {
    id: ExpressionId,
    span: Span,
    expression: Expression,
    escaping: bool,
    name: Option<NodeId>,
    alias_covered: bool,
    alias_witnesses: BTreeSet<UnitExpressionId>,
    previous: Option<ReturnFrame<UnitCallableTarget, UnitTypeId, UnitExpressionId>>,
    previous_borrow: Option<super::borrow_result::BorrowReturnContext>,
    previous_borrow_delivery: bool,
    previous_indexed_caller: Option<crate::type_checking::UnitItemId>,
    diagnostic_count: usize,
}

#[allow(
    clippy::large_enum_variant,
    reason = "The cursor holds one step and keeps completed flows inline instead of allocating on every expression"
)]
pub(super) enum ExpressionStep {
    Complete(Flows),
    Group(ExpressionId, State),
}

enum ResumeExpression {
    Group(ExpressionFrame),
    Left(ExpressionFrame, UnitShortCircuitPlan),
    Right(ExpressionFrame, Box<Flows>),
}

impl Checker<'_> {
    fn callable_type(&self, expression: ExpressionId) -> Option<UnitTypeId> {
        self.typed
            .expression_type(self.unit_expression(expression))
            .filter(|ty| {
                matches!(
                    self.typed.signatures().types().get(*ty),
                    Some(UnitTypeKind::Function { .. })
                )
            })
    }
    pub(super) fn named_callable(&self, expression: ExpressionId) -> Option<UnitCallableTarget> {
        let node = self.parsed.ast().expressions().get(expression).ok()?;
        let (span, explicit) = match node.payload() {
            Expression::Name => (node.span(), false),
            Expression::CallableReference {
                receiver: None,
                name_span,
                ..
            } => (*name_span, true),
            _ => return None,
        };
        let reference = self.names.references().iter().find(|reference| {
            reference.source_unit() == self.source_unit && reference.span() == span
        })?;
        let UnitReferenceTarget::Declaration(declaration) = reference.target() else {
            return None;
        };
        let signature = self.typed.signatures().declaration(*declaration)?;
        let callable = signature.callable()?;
        if explicit {
            let ty = self.callable_type(expression)?;
            return (callable.unbound_reference_type() == Some(ty)).then_some(callable.target());
        }
        (callable.has_body()
            && callable.receiver().is_none()
            && callable.type_parameters().is_empty()
            && matches!(
                self.typed.signatures().types().get(signature.ty()),
                Some(UnitTypeKind::Function { .. })
            ))
        .then_some(UnitCallableTarget::Declaration(*declaration))
    }
    pub(super) fn seed_callable_parameter(&self, symbol: UnitSymbolId, state: &mut State) {
        state.origins.attach(&self.callable_sources.arena);
        if self.bindings.contains_key(&symbol)
            && self.typed.symbol_type(symbol).is_some_and(|ty| {
                matches!(
                    self.typed.signatures().types().get(ty),
                    Some(UnitTypeKind::Function { .. })
                )
            })
        {
            state.origins.bind(
                symbol,
                self.callable_sources
                    .leaf(UnitCallableOrigin::Parameter(symbol)),
            );
        }
    }
    pub(super) fn bind_callable_symbol(&self, symbol: UnitSymbolId, state: &mut State) {
        if self.typed.symbol_type(symbol).is_some_and(|ty| {
            matches!(
                self.typed.signatures().types().get(ty),
                Some(UnitTypeKind::Function { .. })
            )
        }) {
            state.origins.bind(symbol, state.origins.result);
        }
    }
    pub(super) fn seed_lambda_parameters(
        &self,
        lambda: ExpressionId,
        state: &mut State,
    ) -> Result<(), OwnershipCheckingError> {
        if let Expression::Lambda { parameters, .. } =
            self.parsed.ast().expressions().get(lambda)?.payload()
        {
            for span in parameters {
                if let Some(symbol) = self.symbols_by_span.get(&super::span_key(*span)).copied() {
                    self.seed_callable_parameter(symbol, state);
                }
            }
        }
        Ok(())
    }
    /// 捕获的函数值在闭包体内仍是形成闭包时的那一个：借用期间来源不能重新赋值。
    pub(super) fn seed_captured_callables(
        &self,
        captures: &[UnitClosureCaptureDescriptor],
        entry: &State,
        state: &mut State,
    ) {
        for capture in captures {
            if let UnitClosureCaptureSource::Symbol(symbol) = capture.source()
                && matches!(
                    self.typed.signatures().types().get(capture.ty()),
                    Some(UnitTypeKind::Function { .. })
                )
            {
                state.origins.bind(symbol, entry.origins.binding(symbol));
            }
        }
    }
    pub(super) fn enter_callable(
        &mut self,
        name: NameMarker,
    ) -> Option<ReturnFrame<UnitCallableTarget, UnitTypeId, UnitExpressionId>> {
        let previous = self.callable_sources.active_return.take();
        let symbol = match name {
            NameMarker::Present(span) => self.symbols_by_span.get(&super::span_key(span)).copied(),
            _ => None,
        };
        let callable = symbol.and_then(|symbol| {
            self.typed
                .signatures()
                .declarations()
                .iter()
                .filter_map(|signature| signature.callable())
                .find(|callable| match callable.target() {
                    UnitCallableTarget::Declaration(declaration) => {
                        self.names.declaration_symbol(declaration) == Some(symbol)
                    }
                    UnitCallableTarget::Symbol(local) => local == symbol,
                })
                // Classifier and companion members are listed under their owner.
                .or_else(|| source_callable_signature(self.typed, UnitCallTarget::Symbol(symbol)))
        });
        if let Some(callable) = callable
            && matches!(
                self.typed.signatures().types().get(callable.return_type()),
                Some(UnitTypeKind::Function { .. })
            )
        {
            self.callable_sources.active_return = Some(ReturnFrame {
                target: callable.target(),
                function_type: callable.return_type(),
                deliveries: Vec::new(),
            });
        }
        previous
    }
    pub(super) fn leave_callable(
        &mut self,
        previous: Option<ReturnFrame<UnitCallableTarget, UnitTypeId, UnitExpressionId>>,
    ) {
        if let Some(frame) = self.callable_sources.active_return.take() {
            self.callable_sources.returns.push(frame);
        }
        self.callable_sources.active_return = previous;
    }
    pub(super) fn check_expression(
        &mut self,
        id: ExpressionId,
        state: State,
        usage: ExpressionUse,
    ) -> Result<Flows, OwnershipCheckingError> {
        self.check_expression_with_escape(id, state, usage, false)
    }

    pub(super) fn check_expression_with_escape(
        &mut self,
        mut id: ExpressionId,
        mut state: State,
        mut usage: ExpressionUse,
        mut escaping: bool,
    ) -> Result<Flows, OwnershipCheckingError> {
        let mut pending = Vec::new();
        'check: loop {
            let mut result = loop {
                let frame = match self.begin_expression(id, &mut state, usage, escaping) {
                    Ok(frame) => frame,
                    Err(error) => break Err(error),
                };
                // Call/member/construction descriptors are keyed by their syntax node.
                let plan = if self.is_constant_use(id) {
                    Ok(None)
                } else {
                    self.short_circuit_plan(id)
                };
                match plan {
                    Ok(Some(plan)) => {
                        self.record_short_circuit_plan(plan);
                        pending.push(ResumeExpression::Left(frame, plan));
                        id = plan.left.expression();
                        usage = ExpressionUse::Read;
                        escaping = false;
                    }
                    Ok(None) => match self.check_expression_inner(id, state, usage, escaping) {
                        Ok(ExpressionStep::Group(inner, incoming)) => {
                            pending.push(ResumeExpression::Group(frame));
                            id = inner;
                            state = incoming;
                        }
                        Ok(ExpressionStep::Complete(flows)) => {
                            break self.complete_expression(frame, Ok(flows));
                        }
                        Err(error) => break self.complete_expression(frame, Err(error)),
                    },
                    Err(error) => break self.complete_expression(frame, Err(error)),
                }
            };
            while let Some(resume) = pending.pop() {
                result = match resume {
                    ResumeExpression::Group(frame) => self.complete_expression(frame, result),
                    ResumeExpression::Right(frame, mut prefix) => {
                        let joined = result.map(|rhs| {
                            prefix.merge(rhs);
                            *prefix
                        });
                        self.complete_expression(frame, joined)
                    }
                    ResumeExpression::Left(frame, plan) => match result {
                        Ok(mut flows) => {
                            let rhs = match plan.rhs() {
                                UnitShortCircuitRhs::Never => None,
                                UnitShortCircuitRhs::Always => flows.next.take(),
                                UnitShortCircuitRhs::Conditional => flows.next.clone(),
                            };
                            if let Some(incoming) = rhs {
                                pending.push(ResumeExpression::Right(frame, Box::new(flows)));
                                id = plan.right.expression();
                                state = incoming;
                                usage = ExpressionUse::Read;
                                escaping = false;
                                continue 'check;
                            }
                            self.complete_expression(frame, Ok(flows))
                        }
                        Err(error) => self.complete_expression(frame, Err(error)),
                    },
                };
            }
            return result;
        }
    }

    fn begin_expression(
        &mut self,
        id: ExpressionId,
        state: &mut State,
        usage: ExpressionUse,
        escaping: bool,
    ) -> Result<ExpressionFrame, OwnershipCheckingError> {
        self.check_borrow_call_use(id, matches!(usage, ExpressionUse::Consume { .. }))?;
        state.origins.attach(&self.callable_sources.arena);
        let ast = self.parsed.ast().expressions().get(id)?;
        let span = ast.span();
        let expression = ast.payload().clone();
        // SPEC-0973：顺序容器 `in` 的二元节点同样是一次调用；Guide v0.94/v0.96：可信扩展属性成员访问（含安全调用 `?.`）同样是一次调用。
        if matches!(expression, Expression::Call { .. })
            || matches!(&expression, Expression::Member { .. }
                if self.typed.call(self.unit_expression(id)).is_some())
            || matches!(&expression, Expression::Binary { operator, .. }
                if matches!(operator, crate::parser::BinaryOperator::In | crate::parser::BinaryOperator::NotIn)
                    && self.typed.call(self.unit_expression(id)).is_some())
        {
            self.entered_calls.insert(self.unit_expression(id));
        }
        let name = if matches!(expression, Expression::Name) {
            if let Some(target) = self.named_callable(id) {
                Some(
                    self.callable_sources
                        .leaf(UnitCallableOrigin::KnownFunction(target)),
                )
            } else {
                self.references_by_span
                    .get(&super::span_key(span))
                    .map(|symbol| state.origins.binding(*symbol))
            }
        } else if matches!(
            expression,
            Expression::CallableReference { receiver: None, .. }
        ) {
            self.named_callable(id).map(|target| {
                self.callable_sources
                    .leaf(UnitCallableOrigin::KnownFunction(target))
            })
        } else {
            None
        };
        let alias_covered = matches!(expression, Expression::Name)
            && self
                .references_by_span
                .get(&super::span_key(span))
                .is_some_and(|symbol| state.escape_witnesses.known_bindings.contains(symbol));
        let alias_witnesses = if matches!(expression, Expression::Name) {
            self.references_by_span
                .get(&super::span_key(span))
                .and_then(|symbol| state.escape_witnesses.bindings.get(symbol))
                .cloned()
                .unwrap_or_default()
        } else {
            Default::default()
        };
        state
            .escape_witnesses
            .forget_expression(self.unit_expression(id));
        state.origins.result = Default::default();
        let is_lambda = matches!(expression, Expression::Lambda { .. });
        let previous = if is_lambda {
            self.callable_sources.active_return.take()
        } else {
            None
        };
        let previous_borrow = if is_lambda {
            self.current_borrow_return.take()
        } else {
            None
        };
        let previous_indexed_caller = if is_lambda {
            self.indexed_caller_item.take()
        } else {
            None
        };
        let previous_borrow_delivery = if is_lambda {
            std::mem::replace(&mut self.checking_borrow_return, false)
        } else {
            self.checking_borrow_return
        };
        Ok(ExpressionFrame {
            id,
            span,
            expression,
            escaping,
            name,
            alias_covered,
            alias_witnesses,
            previous,
            previous_borrow,
            previous_borrow_delivery,
            previous_indexed_caller,
            diagnostic_count: self.diagnostics.len(),
        })
    }

    fn complete_expression(
        &mut self,
        frame: ExpressionFrame,
        checked: Result<Flows, OwnershipCheckingError>,
    ) -> Result<Flows, OwnershipCheckingError> {
        let ExpressionFrame {
            id,
            span,
            expression,
            escaping,
            name,
            alias_covered,
            alias_witnesses,
            previous,
            previous_borrow,
            previous_borrow_delivery,
            previous_indexed_caller,
            diagnostic_count,
        } = frame;
        self.checking_borrow_return = previous_borrow_delivery;
        if matches!(expression, Expression::Lambda { .. }) {
            self.current_borrow_return = previous_borrow;
            self.indexed_caller_item = previous_indexed_caller;
            self.callable_sources.active_return = previous;
        }
        let mut flows = checked?;
        if let Some(next) = &mut flows.next {
            let callable = self.callable_type(id).is_some();
            let nullable_callable = matches!(
                self.typed.expression_type(self.unit_expression(id))
                    .and_then(|ty| self.typed.types().get(ty)),
                Some(UnitTypeKind::Nullable(inner))
                    if matches!(self.typed.types().get(*inner), Some(UnitTypeKind::Function { .. }))
            );
            if nullable_callable
                && self.has_exclusive_capture(next, self.closure_result_origins(id, next)?)
            {
                self.emit_borrow_binding_diagnostic(
                    crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                    "nullable callable cannot yet retain an exclusive closure environment",
                    span,
                )?;
            }
            // Diagnose direct nullable control results before their original release step.
            // These roots are not installed as holders or exported as callable facts.
            if escaping
                && nullable_callable
                && matches!(expression, Expression::If { .. } | Expression::When { .. })
                && self.diagnostics.len() == diagnostic_count
            {
                let roots = self.closure_result_origins(id, next)?;
                self.reject_borrowed_closure_roots(id, next, roots)?;
            }
            if self.diagnostics.len() == diagnostic_count
                && (callable || nullable_callable)
                && !self.loop_spans.contains(self.parsed, span)
            {
                let roots = self.closure_result_origins(id, next)?;
                let mut witnesses = self.freeze_escape_witnesses(roots, next);
                if matches!(expression, Expression::Name) {
                    witnesses.extend(alias_witnesses);
                } else {
                    witnesses.extend(self.escape_result_witnesses(id, next)?);
                }
                next.escape_witnesses
                    .results
                    .insert(self.unit_expression(id), witnesses);
            }
            if self.diagnostics.len() == diagnostic_count {
                self.record_escape_coverage(id, alias_covered, next)?;
            }
            let closure_origins = if callable {
                self.closure_result_origins(id, next)?
            } else {
                Default::default()
            };
            if matches!(expression, Expression::If { .. } | Expression::When { .. }) {
                if self.diagnostics.len() == diagnostic_count {
                    self.allow_move_only_capture_transport(id, next, &closure_origins)?;
                }
                self.release_dead_control_closures(id, &closure_origins, next);
            }
            if callable {
                next.closure_results
                    .insert(self.unit_expression(id), closure_origins);
            }
            let value = if callable {
                match expression {
                    Expression::Name | Expression::CallableReference { receiver: None, .. } => {
                        name.unwrap_or_default()
                    }
                    Expression::Lambda { .. } => self
                        .callable_sources
                        .leaf(UnitCallableOrigin::Lambda(self.unit_expression(id))),
                    Expression::Group { .. } | Expression::If { .. } | Expression::When { .. } => {
                        next.origins.result
                    }
                    Expression::Call { .. }
                        if factory_target(self.typed, self.unit_expression(id)).is_some() =>
                    {
                        self.callable_sources
                            .leaf(UnitCallableOrigin::FactoryResult(self.unit_expression(id)))
                    }
                    Expression::Binary { .. }
                        if self.known_null_closure_rhs(id, &expression)?.is_some() =>
                    {
                        next.origins.result
                    }
                    _ => Default::default(),
                }
            } else {
                Default::default()
            };
            next.origins.result = value;
            if self.callable_type(id).is_some() {
                self.callable_sources.record(
                    self.unit_expression(id),
                    self.unit_expression(id),
                    value,
                    span,
                );
            }
        }
        Ok(flows)
    }
    /// Only a function expression body or an explicit AST Return.value is a return delivery.
    pub(super) fn check_return_expression(
        &mut self,
        id: ExpressionId,
        state: State,
        usage: ExpressionUse,
    ) -> Result<Flows, OwnershipCheckingError> {
        if self.current_borrow_return.is_some() {
            return self.check_borrow_return(id, state);
        }
        let result = self.check_escaping_expression(id, state, usage);
        let flows = result?;
        if let Some(next) = &flows.next {
            let mut value = id;
            while let Expression::Group { expression } =
                self.parsed.ast().expressions().get(value)?.payload()
            {
                value = *expression;
            }
            let direct = matches!(
                self.parsed.ast().expressions().get(value)?.payload(),
                Expression::Name
                    | Expression::Lambda { .. }
                    | Expression::Call { .. }
                    | Expression::CallableReference { receiver: None, .. }
            );
            let ty = self.callable_type(id);
            let span = self.parsed.ast().expressions().get(id)?.span();
            let unit_id = self.unit_expression(id);
            if let Some(frame) = &mut self.callable_sources.active_return {
                frame.deliveries.push((
                    unit_id,
                    next.origins.result,
                    span,
                    direct && ty == Some(frame.function_type),
                ));
            }
        }
        Ok(flows)
    }
}

fn factory_target(
    typed: &crate::type_checking::CompilationUnitTypes,
    expression: UnitExpressionId,
) -> Option<UnitCallableTarget> {
    let call = typed.call(expression)?;
    // 方法与扩展函数同样交付自有闭包：返回的闭包只含 owned capture，不借用接收者。
    let callable = source_callable_signature(typed, call.target())?;
    matches!(
        typed.signatures().types().get(call.return_type()),
        Some(UnitTypeKind::Function { .. })
    )
    .then_some(callable.target())
}

pub(super) fn finish(
    collection: &Collection,
    typed: &crate::type_checking::CompilationUnitTypes,
    capture_index: &CaptureIndex<'_>,
    entered_calls: BTreeSet<UnitExpressionId>,
    interpolation_evaluations: InterpolationEvaluations,
    call_dispatch: BTreeMap<UnitExpressionId, bool>,
    completed_arguments: BTreeSet<UnitExpressionId>,
) -> UnitCallableFacts {
    let graph = collection.arena.borrow();
    let initial = graph.solve(|origin| !matches!(origin, UnitCallableOrigin::FactoryResult(_)));
    let mut returns = Vec::new();
    let mut closure_returns = Vec::new();
    for frame in &collection.returns {
        let [(expression, node, span, true)] = frame.deliveries.as_slice() else {
            continue;
        };
        let origin = match initial.get(*node) {
            Some(UnitCallableOrigin::Lambda(lambda)) if !capture_index.contains_lambda(lambda) => {
                UnitPointerCallableReturnOrigin::Lambda(lambda)
            }
            // A capturing return is a move closure (a borrowed one is rejected, L0137); its
            // environment travels in the value, so it is a closure return, not a pointer.
            Some(UnitCallableOrigin::Lambda(lambda)) => {
                closure_returns.push(UnitClosureCallableReturnSummary::new(
                    frame.target,
                    *expression,
                    lambda,
                    frame.function_type,
                    *span,
                ));
                continue;
            }
            Some(UnitCallableOrigin::KnownFunction(target)) => {
                UnitPointerCallableReturnOrigin::KnownFunction(target)
            }
            _ => continue,
        };
        returns.push(UnitPointerCallableReturnSummary::new(
            frame.target,
            *expression,
            origin,
            frame.function_type,
            *span,
        ));
    }
    // `fun via() = mk(3)`：交付另一次调用返回的闭包，布局沿用那个工厂。工厂可以再转交，
    // 因此逐轮扩展到不再增加为止；互相转交而没有 lambda 的函数始终不登记。
    let solved = loop {
        let solved = graph.solve(|origin| match origin {
            UnitCallableOrigin::FactoryResult(call) => {
                factory_target(typed, call).is_some_and(|target| {
                    returns.iter().any(|summary| summary.target() == target)
                        || closure_returns
                            .iter()
                            .any(|summary| summary.target() == target)
                })
            }
            _ => true,
        });
        let known = closure_returns.len();
        for frame in &collection.returns {
            if let [(expression, node, span, true)] = frame.deliveries.as_slice()
                && let Some(UnitCallableOrigin::FactoryResult(call)) = solved.get(*node)
                && !closure_returns
                    .iter()
                    .any(|summary| summary.target() == frame.target)
            {
                closure_returns.push(UnitClosureCallableReturnSummary::new(
                    frame.target,
                    *expression,
                    call,
                    frame.function_type,
                    *span,
                ));
            }
        }
        if closure_returns.len() == known {
            break solved;
        }
    };
    returns.sort_by_key(|summary| summary.target());
    closure_returns.sort_by_key(|summary| summary.target());
    let origins = collection
        .uses
        .values()
        .filter_map(|(expression, node, span)| {
            solved
                .get(*node)
                .map(|origin| UnitCallableOriginFact::new(*expression, origin, *span))
        })
        .collect();
    UnitCallableFacts {
        call_dispatch,
        completed_arguments,
        entered_calls,
        interpolation_evaluations: interpolation_evaluations.into_values().collect(),
        origins,
        returns,
        closure_returns,
        ..UnitCallableFacts::default()
    }
}
