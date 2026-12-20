use super::*;

impl UnitCallablePlan {
    pub(crate) fn scoped_worker(
        &self,
        key: &UnitFunctionInstanceKey,
    ) -> Option<&super::scoped_owned::Worker> {
        self.scoped_workers.get(key)
    }

    pub(in crate::ssa) fn scoped_site(
        &self,
        caller: SourceToken,
        call: UnitExpressionId,
    ) -> Option<ScopedCallSite> {
        self.scoped_sites.get(&caller)?.get(&call).copied()
    }

    pub(in crate::ssa) fn scoped_snapshot_selections(
        &self,
        caller: SourceToken,
    ) -> impl Iterator<
        Item = (
            UnitExpressionId,
            UnitExpressionId,
            super::scoped_owned::ScalarSnapshotSelection,
            UnitFunctionInstanceKey,
        ),
    > + '_ {
        self.scoped_sites
            .get(&caller)
            .into_iter()
            .flat_map(|sites| sites.iter())
            .filter_map(move |(&call, site)| {
                let route = self.call_site(caller, call)?.dispatch_key()?;
                let forward = self.scoped_worker(route)?.forward?;
                let delivery = site.at(0)?.delivery;
                Some((
                    delivery.formation,
                    call,
                    delivery.scalar_snapshot?,
                    UnitFunctionInstanceKey::for_entry(forward.target),
                ))
            })
    }

    pub(in crate::ssa) fn has_scoped_calls(&self, caller: SourceToken) -> bool {
        self.scoped_sites.contains_key(&caller)
    }
}

impl<'a> CallablePlanner<'a> {
    pub(in crate::ssa::unit_plan) fn has_scoped_worker(
        &self,
        key: &UnitFunctionInstanceKey,
    ) -> bool {
        self.plan.scoped_worker(key).is_some()
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::ssa::unit_plan) fn scoped_owning_call(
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
        if let Some((worker, forward)) = self
            .plan
            .scoped_worker(source)
            .and_then(|worker| worker.forward.map(|forward| (*worker, forward)))
        {
            if worker.invoke != call.expression()
                || forward.target != declaration
                || key != &UnitFunctionInstanceKey::for_entry(declaration)
                || entries.contains(&declaration)
                || self
                    .plan
                    .scoped_worker(key)
                    .is_none_or(|terminal| terminal.forward.is_some())
            {
                return Err(refused());
            }
            self.plan
                .record_checked_route(caller, call.expression(), resolved, true, span)?;
            return Ok(Some(true));
        }
        let worker = if let Some(existing) = self.plan.scoped_worker(key) {
            *existing
        } else {
            let relay_source = self.parsed[template.source_unit.index()];
            if let Some(direct) = scoped_owned::worker(
                template,
                relay_source,
                self.typed,
                self.owned,
                &self.scoped_evidence,
                self.names,
            ) {
                direct
            } else {
                let caller_source = call.expression().source_unit();
                let proof = scoped_owned::relay::nominate(
                    &scoped_owned::CheckedSource {
                        source: caller_source,
                        parsed: self.parsed[caller_source.index()],
                        typed: self.typed,
                        owned: self.owned,
                        evidence: &self.scoped_evidence,
                    },
                    call,
                    template,
                    relay_source,
                    self.names,
                    self.parsed,
                    |terminal| {
                        let index = self
                            .by_target
                            .get(&UnitCallableTarget::Declaration(terminal))?;
                        let target = self.templates.get(*index)?;
                        Some((target, *self.parsed.get(target.source_unit.index())?))
                    },
                )
                .ok_or_else(refused)?;
                let terminal_key = UnitFunctionInstanceKey::for_entry(proof.terminal);
                if entries.contains(&proof.terminal)
                    || self.plan.scoped_worker(&terminal_key).is_some()
                    || proof.terminal_worker.forward.is_some()
                {
                    return Err(refused());
                }
                self.plan
                    .scoped_workers
                    .insert(terminal_key, proof.terminal_worker);
                scoped_owned::Worker {
                    formal: proof.ingress.formal,
                    invoke: proof.forward,
                    parameter_span: proof.ingress_parameter_span,
                    invariant_provider: None,
                    second: None,
                    locals: None,
                    rhs: None,
                    nested: None,
                    forward: Some(scoped_owned::relay::Forward {
                        actual: proof.actual,
                        target: proof.terminal,
                    }),
                }
            }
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
                &scoped_owned::CheckedSource {
                    source: site.source_unit(),
                    parsed: self.parsed[site.source_unit().index()],
                    typed: self.typed,
                    owned: self.owned,
                    evidence: &self.scoped_evidence,
                },
                call,
                worker,
                ordinal,
                self.names,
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
}
