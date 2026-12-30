//! Execute the real reachable Unit worklist with a single sealed ordinary
//! source nomination, subject to the exact declaration ABI, Refine and
//! independent immutable SSA verification before the native driver.
use super::*;

#[derive(Clone, Copy, Debug)]
pub(in crate::ssa) struct WorklistRequest(AuthoredIdentity);
impl WorklistRequest {
    pub(in crate::ssa) fn authored(self) -> AuthoredIdentity {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ssa::unit_plan) struct WorklistReceipt {
    authored: AuthoredIdentity,
    caller_token: SourceToken,
    worker_token: SourceToken,
    worker_key: UnitFunctionInstanceKey,
    token: CallableToken,
}

impl WorklistReceipt {
    fn exact(&self, plan: &UnitCallablePlan) -> bool {
        let source = self.authored.source;
        self.caller_token != self.worker_token
            && plan.source(self.caller_token)
                == Some(&UnitFunctionInstanceKey::for_entry(self.authored.caller))
            && plan.source(self.worker_token) == Some(&self.worker_key)
            && self.worker_key.target() == UnitCallableTarget::Declaration(source.declaration)
            && self.worker_key.type_arguments() == [source.concrete]
            && self.worker_key.static_self().is_none()
            && self.worker_key.deinit_owner().is_none()
            && self.worker_key.callable_arguments() == [(0, self.token)]
            && matches!(
                plan.callable(self.token),
                Some(CallableKey::Lambda { owner, expression })
                    if *owner == self.caller_token && *expression == source.formation
            )
            && plan.callable_return(self.worker_token)
                == Some(UnitPlannedCallableReturn {
                    callable: self.token,
                    function_type: source.concrete,
                })
    }
}

impl OrdinaryIdentityAuthority<'_> {
    pub(in crate::ssa) fn request(
        &self,
        caller: DeclarationId,
        ingress: UnitExpressionId,
    ) -> Option<WorklistRequest> {
        self.nominate(caller, ingress).map(WorklistRequest)
    }

    #[cfg(test)]
    pub(in crate::ssa) fn stage_worklist(
        &self,
        caller: DeclarationId,
        ingress: UnitExpressionId,
    ) -> Result<bool, LoweringError> {
        let Some(authored) = self.nominate(caller, ingress) else {
            return Ok(false);
        };
        let missing = || lowering_error(LoweringErrorKind::MissingFact, authored.ingress_span);
        let plan = crate::ssa::unit_plan::plan_unit_root_set_inner(
            &self.parsed,
            self.names,
            self.typed,
            self.owned,
            &[caller],
            crate::ssa::unit_plan::MAX_UNIT_GENERIC_INSTANCES,
            true,
            None,
            None,
            Some(WorklistRequest(authored)),
            None,
        )?;
        let instances = &plan[..];
        let callables = plan.callable_plan();
        let fact = callables.ordinary_identity.as_ref().ok_or_else(missing)?;
        if fact.authored != authored
            || !fact.exact(callables)
            || callables
                .call_site(fact.caller_token, ingress)
                .is_none_or(|route| {
                    route.dispatch_key() != Some(&fact.worker_key) || !route.delegation().is_empty()
                })
        {
            return Err(missing());
        }
        // This consumes the actual plan without offering it to any caller.
        // There must be exactly one real Worklist worker and one root, using
        // the same concrete token; no alternate specialization is published.
        let workers = instances
            .iter()
            .filter(|instance| instance.key().target() == fact.worker_key.target())
            .collect::<Vec<_>>();
        let [worker] = workers.as_slice() else {
            return Err(missing());
        };
        let mut callers = instances
            .iter()
            .filter(|row| row.key() == &UnitFunctionInstanceKey::for_entry(authored.caller));
        if worker.key() != &fact.worker_key
            || worker.source_token() != fact.worker_token
            || worker.owner().is_some()
            || worker.span() != authored.worker_item_span
            || worker.source_unit() != ingress.source_unit()
            || worker.substitutions().len() != 1
            || !worker
                .substitutions()
                .values()
                .all(|ty| *ty == authored.source.concrete)
            || callers.next().is_none_or(|row| {
                row.source_token() != fact.caller_token || row.span() != authored.caller_item_span
            })
            || callers.next().is_some()
        {
            return Err(missing());
        }
        // Use this exact actual reachable instance plan for declaration only.
        // No body or object can be published from the test-only bridge.
        crate::ssa::unit_lower::observe_ordinary_identity_declarations(
            &self.parsed,
            self.names,
            self.typed,
            self.owned,
            plan,
            authored,
        )?;
        Ok(true)
    }
}

impl UnitCallablePlan {
    /// A malformed receipt cannot cause its nominated body to take
    /// Compatibility; declaration and final verification check exact identity.
    pub(in crate::ssa) fn identity_participant(&self, source: SourceToken) -> bool {
        self.ordinary_identity
            .as_ref()
            .is_some_and(|fact| [fact.caller_token, fact.worker_token].contains(&source))
    }

    pub(in crate::ssa) fn staged_identity_authored(
        &self,
    ) -> Result<Option<AuthoredIdentity>, LoweringError> {
        let Some(fact) = self.ordinary_identity.as_ref() else {
            return Ok(None);
        };
        self.staged_identity_abi(&fact.worker_key, fact.authored.worker_item_span)
            .map(|row| row.map(|(authored, _)| authored))
    }

    pub(in crate::ssa) fn staged_identity_body(
        &self,
        source: SourceToken,
    ) -> Option<(AuthoredIdentity, bool)> {
        let fact = self.ordinary_identity.as_ref()?;
        if !fact.exact(self) || ![fact.caller_token, fact.worker_token].contains(&source) {
            return None;
        }
        Some((fact.authored, source == fact.worker_token))
    }

    pub(in crate::ssa) fn staged_identity_abi(
        &self,
        key: &UnitFunctionInstanceKey,
        span: Span,
    ) -> Result<Option<(AuthoredIdentity, CallableToken)>, LoweringError> {
        let Some(fact) = self.ordinary_identity.as_ref() else {
            return Ok(None);
        };
        if key != &fact.worker_key {
            return Ok(None);
        }
        if !fact.exact(self)
            || self
                .call_site(fact.caller_token, fact.authored.source.ingress)
                .is_none_or(|row| row.dispatch_key() != Some(key) || !row.delegation().is_empty())
        {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        Ok(Some((fact.authored, fact.token)))
    }
}

impl CallablePlanner<'_> {
    pub(in crate::ssa::unit_plan) fn install_identity_request(
        &mut self,
        request: Option<WorklistRequest>,
    ) {
        self.identity_request = request;
    }

    pub(in crate::ssa::unit_plan::callable_instances) fn stage_identity_ingress(
        &mut self,
        caller: SourceToken,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        call: &UnitCallDescriptor,
        resolved: &mut ResolvedUnitCallInstance,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        span: Span,
    ) -> Result<bool, LoweringError> {
        let Some(WorklistRequest(authored)) = self.identity_request else {
            return Ok(false);
        };
        let source = authored.source;
        if call.expression() != source.ingress {
            return Ok(false);
        }
        let missing = || lowering_error(LoweringErrorKind::MissingFact, authored.ingress_span);
        let [mapping] = call.arguments() else {
            return Err(missing());
        };
        if self.plan.ordinary_identity.is_some()
            || self.plan.call_site(caller, source.ingress).is_some()
            || self.plan.source(caller)
                != Some(&UnitFunctionInstanceKey::for_entry(authored.caller))
            || !substitutions.is_empty()
            || span != authored.ingress_span
            || call.target() != UnitCallTarget::Declaration(source.declaration)
            || call.receiver().is_some()
            || call.aborts()
            || call.result_source() != lang_frontend::type_checking::CallableResultSource::Owned
            || call.instance().type_arguments() != [source.concrete]
            || call.return_type() != source.concrete
            || (
                mapping.parameter_index(),
                mapping.argument_index(),
                mapping.mode(),
                mapping.parameter_type(),
            ) != (0, 0, ParameterMode::Value, source.concrete)
            || mapping.crosses_thread()
            || self.owned.call_may_dispatch(source.ingress) != Some(true)
            || !self.owned.call_argument_completed(source.operand)
            || resolved.key().target() != UnitCallableTarget::Declaration(source.declaration)
            || resolved.key().type_arguments() != [source.concrete]
            || resolved.key().static_self().is_some()
            || resolved.key().deinit_owner().is_some()
            || !resolved.key().callable_arguments().is_empty()
            || !resolved.delegation().is_empty()
        {
            return Err(missing());
        }
        let token = self
            .origin(
                caller,
                substitutions,
                source.operand,
                pending,
                authored.operand_span,
            )?
            .ok_or_else(missing)?;
        if !matches!(self.plan.callable(token),Some(CallableKey::Lambda{owner,expression})
            if *owner==caller && *expression==source.formation)
        {
            return Err(missing());
        }
        resolved.key.callable_arguments = vec![(0, token)];
        let worker_key = resolved.key().clone();
        let worker_token = self.reserve_source(&worker_key, authored.worker_item_span)?;
        let target_substitutions = self.substitutions(&worker_key, authored.worker_item_span)?;
        if self
            .plan
            .returns
            .insert(
                worker_token,
                UnitPlannedCallableReturn {
                    callable: token,
                    function_type: source.concrete,
                },
            )
            .is_some()
        {
            return Err(missing());
        }
        self.plan.ordinary_identity = Some(WorklistReceipt {
            authored,
            caller_token: caller,
            worker_token,
            worker_key,
            token,
        });
        // Reuse ordinary route reservation, including its first argument
        // validation, then the ordinary worklist queues the exact key and
        // invokes the second validation and freeze_pointer_return.
        self.reserve_checked_route(
            caller,
            source.ingress,
            resolved,
            &target_substitutions,
            true,
            span,
        )?;
        Ok(true)
    }

    pub(in crate::ssa::unit_plan::callable_instances) fn staged_identity_worker(
        &self,
        key: &UnitFunctionInstanceKey,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        span: Span,
    ) -> Result<bool, LoweringError> {
        let Some(fact) = self.plan.ordinary_identity.as_ref() else {
            return Ok(false);
        };
        if key != &fact.worker_key {
            return Ok(false);
        }
        let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
        let source = fact.authored.source;
        let sig = unit_callable_signature(self.typed, key.target()).ok_or_else(missing)?;
        let [parameter] = sig.parameters() else {
            return Err(missing());
        };
        let [type_param] = sig.type_parameters() else {
            return Err(missing());
        };
        if self
            .identity_request
            .is_none_or(|WorklistRequest(authored)| authored != fact.authored)
            || !fact.exact(&self.plan)
            || substitutions.len() != 1
            || substitutions.get(type_param) != Some(&source.concrete)
            || parameter.symbol() != Some(source.formal)
            || parameter.mode() != ParameterMode::Value
            || parameter.ty() != sig.return_type()
            || resolve_concrete_type(
                self.typed,
                parameter.ty(),
                substitutions,
                None,
                parameter.span(),
            )? != source.concrete
            || resolve_concrete_type(
                self.typed,
                sig.return_type(),
                substitutions,
                None,
                fact.authored.return_site_span,
            )? != source.concrete
        {
            return Err(missing());
        }
        Ok(true)
    }
}
