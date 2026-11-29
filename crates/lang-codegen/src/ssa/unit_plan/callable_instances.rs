//! Unit source identities and frozen routes consume the sealed frontend provenance tables.
mod pending_owned;
mod route_plan;
use pending_owned::PendingOwnedArm;
mod runtime_callback_scope;

use runtime_callback_scope::RuntimeCallbackScope;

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
    scoped_workers: BTreeMap<UnitFunctionInstanceKey, super::scoped_owned::Worker>,
    scoped_sites: BTreeMap<SourceToken, BTreeMap<UnitExpressionId, ScopedCallSite>>,
    display_sites: BTreeMap<(SourceToken, UnitExpressionId), PlannedUnitCallSite>,
    returns: BTreeMap<SourceToken, UnitPlannedCallableReturn>,
    runtime_callbacks: BTreeMap<SourceToken, BTreeMap<UnitExpressionId, CallableToken>>,
    /// ADR-0034: concrete callables passed to Borrow function parameters, by caller and argument
    /// expression. The callee receives a view, so the callable never specializes the callee.
    borrowed_arguments: BTreeMap<SourceToken, BTreeMap<UnitExpressionId, CallableToken>>,
    /// Views formed by completed operands even when a later operand prevents invocation.
    prefix_views: BTreeMap<UnitTypeId, Span>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScopedCallSite {
    first: ScopedCallArgument,
    second: Option<ScopedCallArgument>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScopedCallArgument {
    pub(crate) token: CallableToken,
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
    templates: &'a [UnitFunctionTemplate],
    by_target: &'a BTreeMap<UnitCallableTarget, usize>,
    scoped_evidence: super::scoped_owned::Evidence,
}

impl UnitCallablePlan {
    pub(crate) fn scoped_worker(
        &self,
        key: &UnitFunctionInstanceKey,
    ) -> Option<&super::scoped_owned::Worker> {
        self.scoped_workers.get(key)
    }

    pub(crate) fn scoped_site(
        &self,
        caller: SourceToken,
        call: UnitExpressionId,
    ) -> Option<ScopedCallSite> {
        self.scoped_sites.get(&caller)?.get(&call).copied()
    }

    pub(crate) fn has_scoped_calls(&self, caller: SourceToken) -> bool {
        self.scoped_sites.contains_key(&caller)
    }
}

impl<'a> CallablePlanner<'a> {
    pub(super) fn has_scoped_worker(&self, key: &UnitFunctionInstanceKey) -> bool {
        self.plan.scoped_worker(key).is_some()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn scoped_owning_call(
        &mut self,
        caller: SourceToken,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        call: &UnitCallDescriptor,
        resolved: &ResolvedUnitCallInstance,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        entries: &BTreeSet<DeclarationId>,
        span: Span,
    ) -> Result<Option<bool>, LoweringError> {
        use super::scoped_owned;
        let key = resolved.key();
        if !scoped_owned::can_receive(self.typed, key) {
            return Ok(None);
        }
        let refused = || lowering_error(LoweringErrorKind::UnsupportedNode, span);
        let UnitCallableTarget::Declaration(declaration) = key.target() else {
            return Err(refused());
        };
        let source = self.plan.source(caller).ok_or_else(refused)?;
        let template = self
            .by_target
            .get(&key.target())
            .and_then(|&i| self.templates.get(i))
            .ok_or_else(refused)?;
        if !resolved.delegation().is_empty()
            || call.target() != UnitCallTarget::Declaration(declaration)
            || entries.contains(&declaration)
            || source.is_specialized()
            || source.deinit_owner().is_some()
            || self.plan.call_site(caller, call.expression()).is_some()
        {
            return Err(refused());
        }
        let worker = if let Some(existing) = self.plan.scoped_worker(key) {
            *existing
        } else {
            scoped_owned::worker(
                template,
                self.parsed[template.source_unit.index()],
                self.typed,
                self.owned,
                &self.scoped_evidence,
                self.names,
            )
            .ok_or_else(refused)?
        };
        let formations = match (worker.rhs, worker.nested) {
            (Some(rhs), None) => [Some(rhs.local), None],
            (None, Some(nested)) => [Some(nested.thin), Some(nested.first_local)],
            (None, None) => [None, None],
            _ => return Err(refused()),
        };
        if formations[0].is_some() {
            let template_span = template.span;
            let owner = self.reserve_source(key, template_span)?;
            for formation in formations.into_iter().flatten() {
                let token = self
                    .origin(owner, &BTreeMap::new(), formation, pending, template_span)?
                    .ok_or_else(refused)?;
                if !matches!(self.plan.callable(token), Some(CallableKey::Lambda { owner: actual, expression })
                    if *actual == owner && *expression == formation)
                {
                    return Err(refused());
                }
            }
        }
        let site = call.expression();
        let mut scoped_argument = |ordinal| {
            let delivery = scoped_owned::delivery(
                site.source_unit(),
                self.parsed[site.source_unit().index()],
                self.typed,
                self.owned,
                &self.scoped_evidence,
                call,
                worker,
                ordinal,
            )
            .ok_or_else(refused)?;
            let token = self
                .origin(caller, substitutions, delivery.formation, pending, span)?
                .ok_or_else(refused)?;
            if delivery.ordinal != ordinal
                || !matches!(self.plan.callable(token), Some(CallableKey::Lambda { owner, expression })
                    if *owner == caller && *expression == delivery.formation)
            {
                return Err(refused());
            }
            Ok(ScopedCallArgument { delivery, token })
        };
        let first = scoped_argument(worker.argument_ordinal(0).ok_or_else(refused)?)?;
        let second = match worker.owners() {
            1 => None,
            2 => Some(scoped_argument(
                worker.argument_ordinal(1).ok_or_else(refused)?,
            )?),
            _ => return Err(refused()),
        };
        if second.is_some_and(|second| {
            first.delivery.argument == second.delivery.argument
                || first.delivery.moved == second.delivery.moved
                || first.token == second.token
        }) {
            return Err(refused());
        }
        self.plan
            .record_checked_route(caller, site, resolved, true, span)?;
        self.plan
            .scoped_workers
            .entry(key.clone())
            .or_insert(worker);
        if self
            .plan
            .scoped_sites
            .entry(caller)
            .or_default()
            .insert(site, ScopedCallSite { first, second })
            .is_some()
        {
            return Err(refused());
        }
        Ok(Some(true))
    }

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
            templates,
            by_target,
            scoped_evidence: Default::default(),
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
        let pending = self.plan.is_pending_owned_instance(key);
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
        let Expression::Call { arguments, .. } = parsed
            .ast()
            .expressions()
            .get(call.expression().expression())
            .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?
            .payload()
        else {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        };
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

    fn origin(
        &mut self,
        caller: SourceToken,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        expression: UnitExpressionId,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        span: Span,
    ) -> Result<Option<CallableToken>, LoweringError> {
        let fact = self
            .owned
            .callable_origin(expression)
            .ok_or_else(|| lowering_error(LoweringErrorKind::UnsupportedNode, span))?;
        match fact.origin() {
            UnitCallableOrigin::Lambda(lambda) => {
                self.owned
                    .closure(lambda)
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
                let static_self = self
                    .plan
                    .source(caller)
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?
                    .static_self();
                // A selected callback origin does not supply an ABI for captured Functions.
                for capture in self.owned.captures_of(lambda) {
                    let ty = resolve_concrete_type(
                        self.typed,
                        capture.ty(),
                        substitutions,
                        static_self,
                        capture.reference_span(),
                    )?;
                    if contains_function(self.typed, ty) {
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

    /// Every reachable pointer factory needs a frozen return ABI, including direct constructors.
    pub(super) fn freeze_pointer_return(
        &mut self,
        factory: SourceToken,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        span: Span,
    ) -> Result<(), LoweringError> {
        if self.plan.callable_return(factory).is_some() {
            return Ok(());
        }
        let key = self
            .plan
            .source(factory)
            .cloned()
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let Some(summary) = self.owned.pointer_callable_return(key.target()) else {
            // SPEC-0365: a capturing (move) closure return keeps its concrete identity.
            if let Some(summary) = self.owned.closure_callable_return(key.target()).copied() {
                return self.freeze_closure_return(factory, &key, summary, span);
            }
            return Ok(());
        };
        let signature = unit_callable_signature(self.typed, key.target())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        if summary.function_type() != signature.return_type() {
            return Err(lowering_error(
                LoweringErrorKind::MissingFact,
                summary.span(),
            ));
        }
        let factory_substitutions = self.substitutions(&key, span)?;
        let function_type = resolve_concrete_type(
            self.typed,
            summary.function_type(),
            &factory_substitutions,
            key.static_self(),
            summary.span(),
        )?;
        let return_value_type = self
            .typed
            .expression_type(summary.return_value())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, summary.span()))?;
        let actual = resolve_concrete_type(
            self.typed,
            return_value_type,
            &factory_substitutions,
            key.static_self(),
            summary.span(),
        )?;
        if function_type != actual
            || !matches!(
                self.typed.types().get(function_type),
                Some(UnitTypeKind::Function { .. })
            )
        {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        let callable = match summary.origin() {
            UnitPointerCallableReturnOrigin::Lambda(lambda) => {
                let template = &self.templates[*self
                    .by_target
                    .get(&key.target())
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?];
                let node = self
                    .parsed
                    .get(lambda.source_unit().index())
                    .and_then(|parsed| parsed.ast().expressions().get(lambda.expression()).ok())
                    .ok_or_else(|| {
                        lowering_error(LoweringErrorKind::MissingFact, summary.span())
                    })?;
                if lambda.source_unit() != template.source_unit
                    || !span_contains(template.span, node.span())
                    || self.owned.closure(lambda).is_none()
                    || self.owned.captures_of(lambda).next().is_some()
                {
                    return Err(lowering_error(
                        LoweringErrorKind::MissingFact,
                        summary.span(),
                    ));
                }
                self.plan
                    .arena
                    .intern_callable(CallableKey::Lambda {
                        owner: factory,
                        expression: lambda,
                    })
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, summary.span()))?
            }
            UnitPointerCallableReturnOrigin::KnownFunction(target) => {
                self.known_function(target, pending, summary.span())?
            }
        };
        self.plan.returns.insert(
            factory,
            UnitPlannedCallableReturn {
                callable,
                function_type,
            },
        );
        Ok(())
    }

    /// ADR-0034 §4: the returned move closure's concrete layout is the factory's return ABI.
    fn freeze_closure_return(
        &mut self,
        factory: SourceToken,
        key: &UnitFunctionInstanceKey,
        summary: lang_frontend::ownership_checking::UnitClosureCallableReturnSummary,
        span: Span,
    ) -> Result<(), LoweringError> {
        let signature = unit_callable_signature(self.typed, key.target())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        if summary.function_type() != signature.return_type() {
            return Err(lowering_error(
                LoweringErrorKind::MissingFact,
                summary.span(),
            ));
        }
        let factory_substitutions = self.substitutions(key, span)?;
        let function_type = resolve_concrete_type(
            self.typed,
            summary.function_type(),
            &factory_substitutions,
            key.static_self(),
            summary.span(),
        )?;
        let lambda = summary.origin();
        let template = &self.templates[*self
            .by_target
            .get(&key.target())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?];
        let node = self
            .parsed
            .get(lambda.source_unit().index())
            .and_then(|parsed| parsed.ast().expressions().get(lambda.expression()).ok())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, summary.span()))?;
        if lambda.source_unit() != template.source_unit
            || !span_contains(template.span, node.span())
            || self
                .owned
                .closure(lambda)
                .is_none_or(|closure| !closure.move_owned())
            || self.owned.captures_of(lambda).next().is_none()
            || !matches!(
                self.typed.types().get(function_type),
                Some(UnitTypeKind::Function { .. })
            )
        {
            return Err(lowering_error(
                LoweringErrorKind::MissingFact,
                summary.span(),
            ));
        }
        let callable = self
            .plan
            .arena
            .intern_callable(CallableKey::Lambda {
                owner: factory,
                expression: lambda,
            })
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, summary.span()))?;
        self.plan.returns.insert(
            factory,
            UnitPlannedCallableReturn {
                callable,
                function_type,
            },
        );
        Ok(())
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
