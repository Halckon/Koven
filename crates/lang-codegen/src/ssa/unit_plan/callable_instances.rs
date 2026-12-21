//! Unit source identities and frozen routes consume the sealed frontend provenance tables.
mod freeze_return;
mod pending_owned;
mod route_plan;
use pending_owned::PendingOwnedArm;
mod runtime_callback_scope;
mod scoped_borrowed;
mod scoped_calls;
mod thin_owned;
pub(in crate::ssa) use scoped_borrowed::{
    BorrowedCallbackCustody, BorrowedForward, is_scalar_value_class,
};
pub(in crate::ssa) use thin_owned::{ThinOwnedExit, ThinOwnedWorker};

use runtime_callback_scope::{BorrowedArmIndex, RuntimeCallbackScope};

use lang_frontend::ownership_checking::UnitLoweringFacts;

use super::*;
mod display;
use crate::ssa::lowering_support::callable_instances::{CallableArena, CallableKey};
use lang_frontend::{
    ownership_checking::{UnitCallableOrigin, UnitPointerCallableReturnOrigin},
    parser::{Expression, Statement},
    type_checking::{ParameterMode, UnitCallDescriptor},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PlannedUnitCallSite {
    key: UnitFunctionInstanceKey,
    delegation: Vec<UnitDelegatedCallRoute>,
    dispatches: bool,
}

impl PlannedUnitCallSite {
    pub(crate) fn key(&self) -> &UnitFunctionInstanceKey {
        &self.key
    }

    pub(crate) fn dispatch_key(&self) -> Option<&UnitFunctionInstanceKey> {
        self.dispatches.then_some(&self.key)
    }

    pub(crate) fn delegation(&self) -> &[UnitDelegatedCallRoute] {
        &self.delegation
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct UnitPlannedCallableReturn {
    callable: CallableToken,
    function_type: UnitTypeId,
}

impl UnitPlannedCallableReturn {
    pub(in crate::ssa) const fn callable(self) -> CallableToken {
        self.callable
    }

    pub(crate) const fn function_type(self) -> UnitTypeId {
        self.function_type
    }
}

/// Moved intact into the driver; no runtime owners or LLVM IDs occur in this plan.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct UnitCallablePlan {
    arena: CallableArena<UnitFunctionInstanceKey, UnitExpressionId>,
    routes: BTreeMap<SourceToken, BTreeMap<UnitExpressionId, PlannedUnitCallSite>>,
    pending_owned: BTreeMap<SourceToken, BTreeMap<UnitExpressionId, [PendingOwnedArm; 2]>>,
    pending_owned_instances: BTreeSet<UnitFunctionInstanceKey>,
    thin_owned_workers: BTreeMap<UnitFunctionInstanceKey, ThinOwnedWorker>,
    thin_owned_callers: BTreeSet<SourceToken>,
    thin_owned_declarations: BTreeSet<DeclarationId>,
    scoped_workers: BTreeMap<UnitFunctionInstanceKey, super::scoped_owned::Worker>,
    scoped_sites: BTreeMap<SourceToken, BTreeMap<UnitExpressionId, ScopedCallSite>>,
    display_sites: BTreeMap<(SourceToken, UnitExpressionId), PlannedUnitCallSite>,
    returns: BTreeMap<SourceToken, UnitPlannedCallableReturn>,
    runtime_callbacks: BTreeMap<SourceToken, BTreeMap<UnitExpressionId, CallableToken>>,
    /// ADR-0034: concrete callables passed to Borrow function parameters, by caller and argument
    /// expression. The callee receives a view, so the callable never specializes the callee.
    borrowed_arguments: BTreeMap<SourceToken, BTreeMap<UnitExpressionId, CallableToken>>,
    borrowed_callback_custody: BTreeMap<(SourceToken, UnitExpressionId), BorrowedCallbackCustody>,
    borrowed_callback_formation:
        BTreeMap<(SourceToken, UnitExpressionId), Option<UnitExpressionId>>,
    addressed_functions: BTreeSet<SourceToken>,
    /// Views formed by completed operands even when a later operand prevents invocation.
    prefix_views: BTreeMap<UnitTypeId, Span>,
}

impl UnitCallablePlan {
    pub(in crate::ssa) fn addressed_functions(&self) -> impl Iterator<Item = SourceToken> + '_ {
        self.addressed_functions.iter().copied()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScopedCallSite {
    first: ScopedCallArgument,
    second: Option<ScopedCallArgument>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScopedCallArgument {
    pub(in crate::ssa) token: CallableToken,
    pub(crate) delivery: super::scoped_owned::Delivery,
}

impl ScopedCallSite {
    pub(crate) fn at(self, ordinal: usize) -> Option<ScopedCallArgument> {
        if self.first.delivery.ordinal == ordinal {
            return Some(self.first);
        }
        self.second
            .filter(|argument| argument.delivery.ordinal == ordinal)
    }

    pub(crate) fn argument_ordinal(self, logical: usize) -> Option<usize> {
        match logical {
            0 => Some(self.first.delivery.ordinal),
            1 => self.second.map(|argument| argument.delivery.ordinal),
            _ => None,
        }
    }

    pub(crate) fn owners(self) -> usize {
        1 + usize::from(self.second.is_some())
    }
}

pub(super) struct CallablePlanner<'a> {
    plan: UnitCallablePlan,
    names: &'a ValidatedCompilationUnitNames,
    parsed: &'a [&'a ParsedFile],
    typed: &'a CompilationUnitTypes,
    owned: &'a dyn UnitLoweringFacts,
    runtime_callback_scope: RuntimeCallbackScope,
    borrowed_arm_index: std::cell::OnceCell<Option<BorrowedArmIndex>>,
    templates: &'a [UnitFunctionTemplate],
    by_target: &'a BTreeMap<UnitCallableTarget, usize>,
    scoped_evidence: super::scoped_owned::Evidence,
    scoped_borrowed_evidence: scoped_borrowed::Evidence,
}

impl<'a> CallablePlanner<'a> {
    pub(super) fn new(
        names: &'a ValidatedCompilationUnitNames,
        parsed: &'a [&'a ParsedFile],
        typed: &'a CompilationUnitTypes,
        owned: &'a dyn UnitLoweringFacts,
        templates: &'a [UnitFunctionTemplate],
        by_target: &'a BTreeMap<UnitCallableTarget, usize>,
    ) -> Self {
        Self {
            plan: UnitCallablePlan::default(),
            names,
            parsed,
            typed,
            owned,
            runtime_callback_scope: RuntimeCallbackScope::build(parsed, typed, owned),
            borrowed_arm_index: Default::default(),
            templates,
            by_target,
            scoped_evidence: Default::default(),
            scoped_borrowed_evidence: Default::default(),
        }
    }

    pub(super) fn reserve_source(
        &mut self,
        key: &UnitFunctionInstanceKey,
        span: Span,
    ) -> Result<SourceToken, LoweringError> {
        self.plan.reserve_source(key, span)
    }

    pub(super) fn freeze_runtime_callbacks(
        &mut self,
        caller: SourceToken,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        span: Span,
    ) -> Result<(), LoweringError> {
        let key = self
            .plan
            .source(caller)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        if key.deinit_owner().is_some() {
            return Ok(());
        }
        let template = self
            .by_target
            .get(&key.target())
            .and_then(|index| self.templates.get(*index))
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let source_unit = template.source_unit;
        let source_span = template.span;
        let parsed = self
            .parsed
            .get(source_unit.index())
            .copied()
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        for index in self
            .runtime_callback_scope
            .constructors(source_unit, source_span)
        {
            let descriptor = &self.typed.container_constructions()[index];
            let node = parsed
                .ast()
                .expressions()
                .get(descriptor.expression().expression())
                .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?;
            if !span_contains(source_span, node.span()) {
                continue;
            }
            let Expression::Call { arguments, .. } = node.payload() else {
                return Err(lowering_error(LoweringErrorKind::MissingFact, node.span()));
            };
            let [_, initializer] = arguments.as_slice() else {
                return Err(lowering_error(LoweringErrorKind::MissingFact, node.span()));
            };
            if descriptor.parameter_modes() != [ParameterMode::Borrow, ParameterMode::Borrow] {
                return Err(lowering_error(LoweringErrorKind::MissingFact, node.span()));
            }
            let initializer_id = UnitExpressionId::new(source_unit, initializer.value);
            let initializer_type = self
                .typed
                .expression_type(initializer_id)
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, initializer.span))?;
            if matches!(
                self.typed.types().get(initializer_type),
                Some(UnitTypeKind::Builtin(
                    lang_frontend::type_checking::BuiltinType::Nothing
                ))
            ) {
                // The size prefix runs, but the diverging operand forms no callable to freeze.
                continue;
            }
            let operand_span = parsed
                .ast()
                .expressions()
                .get(initializer.value)
                .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, initializer.span))?
                .span();
            // A view parameter initializer has no concrete callable to freeze (ADR-0034).
            if let Some(token) =
                self.origin(caller, substitutions, initializer_id, pending, operand_span)?
            {
                self.plan
                    .runtime_callbacks
                    .entry(caller)
                    .or_default()
                    .insert(descriptor.expression(), token);
            }
        }
        for index in self
            .runtime_callback_scope
            .map_actions(source_unit, source_span)
        {
            let descriptor = &self.typed.map_with_values()[index];
            let call = descriptor.expression();
            let node = parsed
                .ast()
                .expressions()
                .get(call.expression())
                .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?;
            if !span_contains(source_span, node.span()) {
                continue;
            }
            let action = descriptor.action();
            let action_span = parsed
                .ast()
                .expressions()
                .get(action.expression())
                .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, node.span()))?
                .span();
            if let Some(choice) = self.owned.map_callback_choice(call) {
                let arms = choice.arms();
                if choice.points() != (call, action, action)
                    || choice.loan().call() != call
                    || choice.loan().argument() != action
                    || arms[0].0 == arms[1].0
                    || arms[0].1 == arms[1].1
                    || arms.iter().any(|(formation, source)| {
                        source.source_unit() != source_unit
                            || self.typed.expression_type(*formation)
                                != Some(descriptor.action_type())
                    })
                {
                    return Err(lowering_error(LoweringErrorKind::MissingFact, action_span));
                }
                self.freeze_borrowed_arms(
                    caller,
                    substitutions,
                    action,
                    arms,
                    pending,
                    action_span,
                )?;
                continue;
            }
            if let Some(token) = self.origin(caller, substitutions, action, pending, action_span)? {
                self.plan
                    .runtime_callbacks
                    .entry(caller)
                    .or_default()
                    .insert(call, token);
            }
        }
        Ok(())
    }

    /// Resource bodies are enabled only for lambdas selected by the frozen callable routes.
    pub(super) fn selected_resource_lambdas(
        &self,
        source: SourceToken,
    ) -> BTreeSet<UnitExpressionId> {
        let tokens = self
            .plan
            .routes_for(source)
            .flat_map(|route| {
                route
                    .key
                    .callable_arguments()
                    .iter()
                    .map(|(_, token)| *token)
            })
            .chain(
                self.plan
                    .pending_owned
                    .get(&source)
                    .into_iter()
                    .flat_map(|by_call| by_call.values())
                    .flat_map(|arms| arms.iter())
                    .flat_map(|arm| {
                        arm.key()
                            .callable_arguments()
                            .iter()
                            .map(|(_, token)| *token)
                    }),
            )
            .chain(self.plan.runtime_callbacks_for(source))
            .chain(self.plan.borrowed_arguments(source))
            .chain(
                self.plan
                    .callable_return(source)
                    .map(|value| value.callable()),
            );
        tokens
            .filter_map(|token| match self.plan.callable(token) {
                Some(CallableKey::Lambda { owner, expression }) if *owner == source => {
                    Some(*expression)
                }
                _ => None,
            })
            .collect()
    }

    fn substitutions(
        &self,
        key: &UnitFunctionInstanceKey,
        span: Span,
    ) -> Result<BTreeMap<UnitSymbolId, UnitTypeId>, LoweringError> {
        let template = self
            .by_target
            .get(&key.target())
            .and_then(|index| self.templates.get(*index))
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        if template.type_parameters.len() != key.type_arguments().len() {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        Ok(template
            .type_parameters
            .iter()
            .copied()
            .zip(key.type_arguments().iter().copied())
            .collect())
    }

    /// Ordinary data parameters stay on the old route; only a concrete Function needs a slot.
    fn function_type(
        &self,
        ty: UnitTypeId,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        static_self: Option<UnitTypeId>,
        span: Span,
    ) -> Result<Option<UnitTypeId>, LoweringError> {
        if !matches!(
            self.typed.types().get(ty),
            Some(UnitTypeKind::Function { .. } | UnitTypeKind::TypeParameter(_))
        ) {
            return Ok(None);
        }
        let concrete = resolve_concrete_type(self.typed, ty, substitutions, static_self, span)?;
        Ok(matches!(
            self.typed.types().get(concrete),
            Some(UnitTypeKind::Function { .. })
        )
        .then_some(concrete))
    }

    /// Exact declaration slots are mandatory; signature shape cannot supply an entry environment.
    pub(super) fn validate_arguments(
        &self,
        key: &UnitFunctionInstanceKey,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        span: Span,
    ) -> Result<(), LoweringError> {
        if key.deinit_owner().is_some() {
            return if key.callable_arguments().is_empty() {
                Ok(())
            } else {
                Err(lowering_error(LoweringErrorKind::MissingFact, span))
            };
        }
        let callable = unit_callable_signature(self.typed, key.target())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let pending =
            self.plan.is_pending_owned_instance(key) || self.plan.thin_owned_worker(key).is_some();
        let specialized = if pending {
            let [(0, token)] = key.callable_arguments() else {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            };
            if !matches!(self.plan.callable(*token), Some(CallableKey::Lambda { .. })) {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            }
            true
        } else {
            false
        };
        for (index, parameter) in callable.parameters().iter().enumerate() {
            // ADR-0034: a Borrow function parameter is a view, never a specialization slot.
            if self
                .function_type(
                    parameter.ty(),
                    substitutions,
                    key.static_self(),
                    parameter.span(),
                )?
                .is_some()
                && parameter.mode() != ParameterMode::Borrow
                && !(specialized && index == 0 && parameter.mode() == ParameterMode::Value)
            {
                return Err(lowering_error(
                    LoweringErrorKind::UnsupportedNode,
                    parameter.span(),
                ));
            }
        }
        if !pending && !key.callable_arguments().is_empty() {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        Ok(())
    }

    pub(super) fn specialize_call(
        &mut self,
        caller: SourceToken,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        call: &UnitCallDescriptor,
        resolved: &mut ResolvedUnitCallInstance,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        span: Span,
    ) -> Result<bool, LoweringError> {
        if self
            .plan_pending_owned(caller, substitutions, call, resolved, pending, span)?
            .is_some()
        {
            // The two authenticated instances are already queued; never queue
            // the unspecialized resolved key or publish a joined ordinary route.
            return Ok(false);
        }
        if self.plan_thin_owned(caller, substitutions, call, resolved, pending, span)? {
            return Ok(true);
        }
        let dispatches = self.owned.call_may_dispatch(call.expression()) != Some(false);
        let current = self
            .plan
            .source(caller)
            .cloned()
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let parsed = self
            .parsed
            .get(call.expression().source_unit().index())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let arguments = call
            .source_arguments(parsed)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let signature = unit_callable_signature(self.typed, resolved.key().target())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let target_substitutions = self.substitutions(resolved.key(), span)?;
        let mut slots = Vec::new();
        let mut indices = BTreeSet::new();
        for mapping in call.arguments() {
            let argument = arguments
                .get(mapping.argument_index())
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
            let expression = UnitExpressionId::new(call.expression().source_unit(), argument.value);
            // A call prefix can exit before forming this callback. Other
            // completed operands still need their normal view bindings.
            if !self.owned.call_argument_completed(expression) {
                continue;
            }
            let parameter = signature
                .parameters()
                .get(mapping.parameter_index())
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, argument.span))?;
            let operand_span = parsed
                .ast()
                .expressions()
                .get(argument.value)
                .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, argument.span))?
                .span();
            let Some(expected) = self.function_type(
                parameter.ty(),
                &target_substitutions,
                resolved.key().static_self(),
                operand_span,
            )?
            else {
                continue;
            };
            if !indices.insert(mapping.parameter_index()) || mapping.mode() != parameter.mode() {
                return Err(lowering_error(LoweringErrorKind::MissingFact, operand_span));
            }
            if parameter.mode() != ParameterMode::Borrow {
                return Err(lowering_error(
                    LoweringErrorKind::UnsupportedNode,
                    operand_span,
                ));
            }
            let mapped = resolve_concrete_type(
                self.typed,
                mapping.parameter_type(),
                substitutions,
                current.static_self(),
                operand_span,
            )?;
            let actual = self
                .typed
                .expression_type(expression)
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, operand_span))?;
            let actual = resolve_concrete_type(
                self.typed,
                actual,
                substitutions,
                current.static_self(),
                operand_span,
            )?;
            if actual != expected || mapped != expected {
                return Err(lowering_error(LoweringErrorKind::MissingFact, operand_span));
            }
            if !dispatches {
                self.plan
                    .prefix_views
                    .entry(expected)
                    .or_insert(operand_span);
            }
            let guarded_arms = self
                .owned
                .callback_cleanup(call.expression())
                .and_then(|proof| (proof.points().2 == expression).then(|| proof.arms()))
                .or_else(|| {
                    let proof = self.owned.conditional_alias_view(call.expression())?;
                    let view = proof.view_end()?;
                    (view.call() == call.expression() && view.argument() == expression)
                        .then(|| proof.arms())
                });
            if let Some(arms) = guarded_arms {
                if mapping.parameter_index() != 0 {
                    return Err(lowering_error(LoweringErrorKind::MissingFact, operand_span));
                }
                // The proven caller branches form two distinct concrete lambdas;
                // the original callee still receives the one view ABI. Never
                // intern a concrete token for the conditional expression itself.
                for (formation, _) in arms {
                    if formation.source_unit() != expression.source_unit()
                        || !matches!(self.owned.callable_origin(formation).map(|fact| fact.origin()),
                                Some(UnitCallableOrigin::Lambda(actual)) if actual == formation)
                    {
                        return Err(lowering_error(LoweringErrorKind::MissingFact, operand_span));
                    }
                    let token = self
                        .origin(caller, substitutions, formation, pending, operand_span)?
                        .ok_or_else(|| {
                            lowering_error(LoweringErrorKind::MissingFact, operand_span)
                        })?;
                    self.plan
                        .borrowed_arguments
                        .entry(caller)
                        .or_default()
                        .insert(formation, token);
                }
                continue;
            }
            // ADR-0034: the callee receives a view; the concrete callable is the caller's.
            if self.owned.callable_origin(expression).is_none()
                && self.is_direct_factory_join(parsed, expression, operand_span)?
            {
                continue;
            }
            if let Some(token) =
                self.origin(caller, substitutions, expression, pending, operand_span)?
            {
                self.plan
                    .borrowed_arguments
                    .entry(caller)
                    .or_default()
                    .insert(expression, token);
            }
        }
        slots.sort_by_key(|(slot, _)| *slot);
        resolved.key.callable_arguments = slots;
        self.reserve_checked_route(
            caller,
            call.expression(),
            resolved,
            &target_substitutions,
            dispatches,
            span,
        )?;
        if dispatches {
            self.freeze_borrowed_callback_custody(caller, call);
        }
        Ok(dispatches)
    }

    // Only called once typed operand mapping and the original completed-
    // argument/dispatch queries have been handled by specialization.
    fn reserve_checked_route(
        &mut self,
        caller: SourceToken,
        expression: UnitExpressionId,
        resolved: &ResolvedUnitCallInstance,
        target_substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        dispatches: bool,
        span: Span,
    ) -> Result<(), LoweringError> {
        if dispatches {
            self.validate_arguments(resolved.key(), target_substitutions, span)?;
        }
        self.plan
            .record_checked_route(caller, expression, resolved, dispatches, span)
    }

    /// Direct factory calls are already planned by the unit call worklist.
    /// Refine checks the concrete join layout before borrowing the result.
    fn is_direct_factory_join(
        &self,
        parsed: &ParsedFile,
        argument: UnitExpressionId,
        span: Span,
    ) -> Result<bool, LoweringError> {
        let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
        let root = crate::ssa::borrow_result_support::ungroup(parsed, argument.expression(), span)?;
        let node = parsed
            .ast()
            .expressions()
            .get(root)
            .map_err(|_| missing())?;
        let branches: Vec<_> = match node.payload() {
            Expression::If {
                then_branch,
                else_branch: Some(else_branch),
                ..
            } => {
                vec![*then_branch, *else_branch]
            }
            Expression::When {
                subject: None,
                entries,
                ..
            } => {
                let reachable = self
                    .typed
                    .when_closed_after(UnitExpressionId::new(argument.source_unit(), root))
                    .unwrap_or(entries.len());
                entries.iter().take(reachable).map(|e| e.body).collect()
            }
            _ => return Ok(false),
        };
        if branches.is_empty() {
            return Ok(false);
        }
        for branch in branches {
            let mut stmt = parsed
                .ast()
                .statements()
                .get(branch)
                .map_err(|_| missing())?;
            if let Statement::Block { elements } | Statement::ControlBody { elements } =
                stmt.payload()
            {
                let Some(&last) = elements.last() else {
                    return Ok(false);
                };
                stmt = parsed.ast().statements().get(last).map_err(|_| missing())?;
            }
            let Statement::Expression { expression } = stmt.payload() else {
                return Ok(false);
            };
            let tail = crate::ssa::borrow_result_support::ungroup(parsed, *expression, span)?;
            let tail_id = UnitExpressionId::new(argument.source_unit(), tail);
            let is_factory = self.typed.call(tail_id).is_some_and(|call| {
                matches!(call.target(), UnitCallTarget::Declaration(_))
                    && call.receiver().is_none()
                    && matches!(
                        self.typed.types().get(call.return_type()),
                        Some(UnitTypeKind::Function { .. })
                    )
            });
            if !is_factory && !self.is_direct_factory_join(parsed, tail_id, span)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn freeze_borrowed_arms(
        &mut self,
        caller: SourceToken,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        operand: UnitExpressionId,
        arms: [(UnitExpressionId, UnitSymbolId); 2],
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        operand_span: Span,
    ) -> Result<(), LoweringError> {
        // The proven caller branches form two distinct concrete lambdas;
        // a runtime action or a direct call consumes the selected one. Never
        // intern a concrete token for the conditional expression itself.
        let missing = || lowering_error(LoweringErrorKind::MissingFact, operand_span);
        let owned = self.owned;
        for (formation, source) in arms {
            if formation.source_unit() != operand.source_unit() {
                return Err(missing());
            }
            let capture = self
                .borrowed_arm_index
                .get_or_init(|| BorrowedArmIndex::build(owned))
                .as_ref()
                .and_then(|index| index.capture(owned, formation, source))
                .ok_or_else(missing)?;
            if capture.mode() != lang_frontend::ownership_checking::ClosureCaptureMode::Shared
                || capture.effect()
                    != lang_frontend::ownership_checking::ClosureCaptureEffect::Borrow
                || capture.borrow_kind()
                    != Some(lang_frontend::ownership_checking::LoanKind::Shared)
            {
                return Err(missing());
            }
            let token = self
                .origin(caller, substitutions, formation, pending, operand_span)?
                .ok_or_else(missing)?;
            self.plan
                .borrowed_arguments
                .entry(caller)
                .or_default()
                .insert(formation, token);
        }
        Ok(())
    }

    fn origin(
        &mut self,
        caller: SourceToken,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        expression: UnitExpressionId,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        span: Span,
    ) -> Result<Option<CallableToken>, LoweringError> {
        let evidence = &self.scoped_evidence;
        let fact = evidence
            .source
            .callable_origin(self.owned, expression)
            .ok_or_else(|| lowering_error(LoweringErrorKind::UnsupportedNode, span))?;
        match fact.origin() {
            UnitCallableOrigin::Lambda(lambda) => {
                evidence
                    .source
                    .closure(self.owned, lambda)
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
                let source = self
                    .plan
                    .source(caller)
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
                let static_self = source.static_self();
                // A captured Borrow formal reborrows the existing source ABI.
                for capture in evidence.capture_rows(self.owned.captures(), lambda) {
                    let ty = resolve_concrete_type(
                        self.typed,
                        capture.ty(),
                        substitutions,
                        static_self,
                        capture.reference_span(),
                    )?;
                    if contains_function(self.typed, ty)
                        && !super::borrow_view_capture::is_borrow_view_capture(
                            self.typed, source, *capture, ty,
                        )
                    {
                        return Err(lowering_error(
                            LoweringErrorKind::UnsupportedNode,
                            capture.reference_span(),
                        ));
                    }
                }
                self.plan
                    .arena
                    .intern_callable(CallableKey::Lambda {
                        owner: caller,
                        expression: lambda,
                    })
                    .map(Some)
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))
            }
            UnitCallableOrigin::Parameter(symbol) => {
                let key = self
                    .plan
                    .source(caller)
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
                let signature = unit_callable_signature(self.typed, key.target())
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
                // ADR-0034: a Borrow function parameter is already a view; forwarding it
                // re-borrows the view and freezes no concrete callable.
                signature
                    .parameters()
                    .iter()
                    .find(|parameter| parameter.symbol() == Some(symbol))
                    .filter(|parameter| parameter.mode() == ParameterMode::Borrow)
                    .map(|_| None)
                    .ok_or_else(|| lowering_error(LoweringErrorKind::UnsupportedNode, span))
            }
            UnitCallableOrigin::KnownFunction(target) => {
                self.known_function(target, pending, span).map(Some)
            }
            UnitCallableOrigin::FactoryResult(call) => self
                .factory_return(caller, substitutions, call, pending, span)
                .map(Some),
        }
    }

    pub(super) fn freeze_function_address(
        &mut self,
        target: UnitCallableTarget,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        span: Span,
    ) -> Result<(), LoweringError> {
        let token = self.known_function(target, pending, span)?;
        let Some(CallableKey::KnownFunction { function }) = self.plan.callable(token) else {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        };
        self.plan.addressed_functions.insert(*function);
        Ok(())
    }

    fn known_function(
        &mut self,
        target: UnitCallableTarget,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        span: Span,
    ) -> Result<CallableToken, LoweringError> {
        let signature = unit_callable_signature(self.typed, target)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        if !matches!(target, UnitCallableTarget::Declaration(_))
            || !signature.has_body()
            || signature.receiver().is_some()
            || !signature.type_parameters().is_empty()
        {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        let key = UnitFunctionInstanceKey::for_target(target, Vec::new());
        self.validate_arguments(&key, &BTreeMap::new(), span)?;
        let source = self.reserve_source(&key, span)?;
        pending.insert(key);
        self.plan
            .arena
            .intern_callable(CallableKey::KnownFunction { function: source })
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))
    }

    /// Pointer returns are memoized by the factory's complete source instance, not its call use.
    fn factory_return(
        &mut self,
        caller: SourceToken,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        expression: UnitExpressionId,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        span: Span,
    ) -> Result<CallableToken, LoweringError> {
        let current = self
            .plan
            .source(caller)
            .cloned()
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let call = self
            .typed
            .call(expression)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let UnitCallTarget::Declaration(declaration) = call.target() else {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        };
        if call.receiver().is_some() {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        let key = if let Some(route) = self.plan.call_site(caller, expression) {
            route
                .dispatch_key()
                .ok_or_else(|| lowering_error(LoweringErrorKind::InvalidModel, span))?
                .clone()
        } else {
            let arguments = call
                .instance()
                .type_arguments()
                .iter()
                .map(|ty| {
                    resolve_concrete_type(
                        self.typed,
                        *ty,
                        substitutions,
                        current.static_self(),
                        span,
                    )
                })
                .collect::<Result<Vec<_>, _>>()?;
            let mut resolved = resolve_unit_call_instance(
                self.typed,
                self.owned,
                UnitCallableTarget::Declaration(declaration),
                arguments,
                None,
                span,
            )?;
            if !self.specialize_call(caller, substitutions, call, &mut resolved, pending, span)? {
                return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
            }
            resolved.key
        };
        let factory = self.reserve_source(&key, span)?;
        pending.insert(key);
        self.freeze_pointer_return(factory, pending, span)?;
        let result = self
            .plan
            .callable_return(factory)
            .ok_or_else(|| lowering_error(LoweringErrorKind::UnsupportedNode, span))?;
        let actual = resolve_concrete_type(
            self.typed,
            call.return_type(),
            substitutions,
            current.static_self(),
            span,
        )?;
        if result.function_type() != actual {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        Ok(result.callable())
    }

    pub(super) fn finish(
        self,
        instances: &[UnitPlannedInstance],
    ) -> Result<UnitCallablePlan, LoweringError> {
        for instance in instances {
            if self.plan.source(instance.source_token()) != Some(instance.key()) {
                return Err(lowering_error(
                    LoweringErrorKind::MissingFact,
                    instance.span(),
                ));
            }
        }
        for result in self.plan.returns.values() {
            if self.plan.callable(result.callable()).is_none()
                || !matches!(
                    self.typed.types().get(result.function_type()),
                    Some(UnitTypeKind::Function { .. })
                )
            {
                return Err(LoweringError {
                    kind: LoweringErrorKind::MissingFact,
                    span: None,
                });
            }
        }
        Ok(self.plan)
    }
}

fn contains_function(typed: &CompilationUnitTypes, ty: UnitTypeId) -> bool {
    match typed.types().get(ty) {
        Some(UnitTypeKind::Function { .. }) => true,
        Some(UnitTypeKind::Nullable(inner) | UnitTypeKind::StaticSelf(inner)) => {
            contains_function(typed, *inner)
        }
        Some(
            UnitTypeKind::Nominal { arguments, .. } | UnitTypeKind::Intrinsic { arguments, .. },
        ) => arguments
            .iter()
            .any(|argument| contains_function(typed, *argument)),
        _ => false,
    }
}
