//! Frozen callable route storage, independent of ownership queries.
use super::*;

impl UnitCallablePlan {
    pub(in crate::ssa) fn requires_identity_refine(&self, source: SourceToken) -> bool {
        self.identity_participant(source)
    }
    pub(super) fn reserve_source(
        &mut self,
        key: &UnitFunctionInstanceKey,
        span: Span,
    ) -> Result<SourceToken, LoweringError> {
        self.arena
            .intern_source(key.clone())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))
    }

    /// Lookup only: a concrete nested thunk calls the reader using the
    /// lexical declaration's frozen route, never by creating a new entry.
    pub(in crate::ssa) fn checked_nested_reader(
        &self,
        owner: DeclarationId,
        caller: SourceToken,
        call: UnitExpressionId,
        reader: DeclarationId,
        functions: &BTreeMap<UnitFunctionInstanceKey, crate::ssa::model::FunctionId>,
        span: Span,
    ) -> Result<crate::ssa::model::FunctionId, LoweringError> {
        let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
        let token = self
            .checked_registered_direct_source(owner, caller, call, reader)
            .ok_or_else(missing)?;
        let key = self.source(token).ok_or_else(missing)?;
        functions.get(key).copied().ok_or_else(missing)
    }

    /// Bind an exact authored caller and callee to a frozen ordinary call
    /// site. No dispatches, roots or source tokens are created here.
    pub(in crate::ssa) fn checked_registered_direct_source(
        &self,
        owner: DeclarationId,
        caller: SourceToken,
        call: UnitExpressionId,
        callee: DeclarationId,
    ) -> Option<SourceToken> {
        if owner == callee
            || self.source(caller) != Some(&UnitFunctionInstanceKey::for_entry(owner))
        {
            return None;
        }
        let token = self.registered_direct_source(caller, call)?;
        (self.source(token) == Some(&UnitFunctionInstanceKey::for_entry(callee))).then_some(token)
    }

    // Actual arena reservation and route publication after the caller's
    // checked argument and dispatch decision. No ownership provider needed.
    pub(super) fn record_checked_route(
        &mut self,
        caller: SourceToken,
        expression: UnitExpressionId,
        resolved: &ResolvedUnitCallInstance,
        dispatches: bool,
        span: Span,
    ) -> Result<(), LoweringError> {
        if let Some(previous) = self.call_site(caller, expression) {
            if previous.key() != resolved.key()
                || previous.delegation() != resolved.delegation()
                || previous.dispatches != dispatches
            {
                return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
            }
            return Ok(());
        }

        // Do not create a caller bucket or publish an entry before the dispatch
        // source is actually registered.
        if dispatches {
            self.arena
                .intern_source(resolved.key().clone())
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        }
        self.routes.entry(caller).or_default().insert(
            expression,
            PlannedUnitCallSite {
                key: resolved.key.clone(),
                delegation: resolved.delegation.clone(),
                dispatches,
            },
        );

        Ok(())
    }

    pub(in crate::ssa) fn source(&self, token: SourceToken) -> Option<&UnitFunctionInstanceKey> {
        self.arena.source(token)
    }

    pub(in crate::ssa) fn callable(
        &self,
        token: CallableToken,
    ) -> Option<&CallableKey<UnitExpressionId>> {
        self.arena.callable(token)
    }

    pub(in crate::ssa) fn call_site(
        &self,
        caller: SourceToken,
        expression: UnitExpressionId,
    ) -> Option<&PlannedUnitCallSite> {
        self.routes.get(&caller)?.get(&expression)
    }

    /// Resolve an already-registered ordinary direct dispatch source. This
    /// lookup never adds a source token or treats a delegated route as direct.
    pub(in crate::ssa) fn registered_direct_source(
        &self,
        caller: SourceToken,
        expression: UnitExpressionId,
    ) -> Option<SourceToken> {
        let site = self.call_site(caller, expression)?;
        let key = site.dispatch_key()?;
        if !site.delegation().is_empty()
            || key.is_specialized()
            || !matches!(key.target(), UnitCallableTarget::Declaration(_))
        {
            return None;
        }
        let token = self.arena.existing_source(key)?;
        (self.source(token) == Some(key)).then_some(token)
    }

    pub(in crate::ssa) fn runtime_callback(
        &self,
        source: SourceToken,
        constructor: UnitExpressionId,
    ) -> Option<CallableToken> {
        self.runtime_callbacks
            .get(&source)?
            .get(&constructor)
            .copied()
    }

    pub(in crate::ssa) fn routes_for(
        &self,
        source: SourceToken,
    ) -> impl ExactSizeIterator<Item = &PlannedUnitCallSite> {
        self.routes
            .get(&source)
            .map(BTreeMap::values)
            .unwrap_or_default()
    }

    pub(super) fn runtime_callbacks_for(
        &self,
        source: SourceToken,
    ) -> impl ExactSizeIterator<Item = CallableToken> + '_ {
        self.runtime_callbacks
            .get(&source)
            .map(BTreeMap::values)
            .unwrap_or_default()
            .copied()
    }

    pub(in crate::ssa) fn borrowed_argument(
        &self,
        source: SourceToken,
        argument: UnitExpressionId,
    ) -> Option<CallableToken> {
        self.borrowed_arguments
            .get(&source)?
            .get(&argument)
            .copied()
    }

    /// Consume custody only for the exact lambda of the same frozen named call.
    /// A shared callable view never substitutes for this direct ABI authority.
    pub(in crate::ssa) fn direct_capture_custody(
        &self,
        caller: SourceToken,
        call: UnitExpressionId,
        formation: UnitExpressionId,
    ) -> Option<&BorrowedCallbackCustody> {
        let receipt = self.borrowed_callback_custody.get(&(caller, call))?;
        let dispatch = self.call_site(caller, call)?.dispatch_key()?;
        (receipt.formation == formation
            && &receipt.worker == dispatch
            && (!receipt.invokes.is_empty() || !receipt.forwards.is_empty())
            && self.borrowed_argument(caller, formation) == Some(receipt.callable))
        .then_some(receipt)
    }

    /// Every private helper hop of a direct-capture worker, parents first: the
    /// forwarding call, its concrete helper instance and the hop's evidence.
    pub(in crate::ssa) fn direct_capture_hops<'a>(
        &self,
        receipt: &'a BorrowedCallbackCustody,
    ) -> Option<Vec<(UnitFunctionInstanceKey, &'a BorrowedForward)>> {
        fn walk<'a>(
            plan: &UnitCallablePlan,
            parent: &UnitFunctionInstanceKey,
            hops: &'a [BorrowedForward],
            out: &mut Vec<(UnitFunctionInstanceKey, &'a BorrowedForward)>,
        ) -> Option<()> {
            let token = plan.arena.existing_source(parent)?;
            for hop in hops {
                let route = plan.call_site(token, hop.call)?;
                let key = route.dispatch_key()?;
                if !route.delegation().is_empty()
                    || key.target() != hop.target
                    || !key.callable_arguments().is_empty()
                    || key.static_self().is_some()
                    || out.iter().any(|(_, seen)| seen.call == hop.call)
                {
                    return None;
                }
                let key = key.clone();
                out.push((key.clone(), hop));
                walk(plan, &key, &hop.forwards, out)?;
            }
            Some(())
        }
        let mut out = Vec::new();
        walk(self, &receipt.worker, &receipt.forwards, &mut out)?;
        Some(out)
    }

    pub(in crate::ssa) fn direct_capture_formation(
        &self,
        caller: SourceToken,
        formation: UnitExpressionId,
    ) -> Option<(UnitExpressionId, &BorrowedCallbackCustody)> {
        let call = (*self.borrowed_callback_formation.get(&(caller, formation))?)?;
        Some((call, self.direct_capture_custody(caller, call, formation)?))
    }

    /// Every concrete callable a source passes to a Borrow function parameter.
    pub(in crate::ssa) fn borrowed_arguments(
        &self,
        source: SourceToken,
    ) -> impl ExactSizeIterator<Item = CallableToken> + '_ {
        self.borrowed_arguments
            .get(&source)
            .map(BTreeMap::values)
            .unwrap_or_default()
            .copied()
    }

    pub(in crate::ssa) fn prefix_views(&self) -> impl Iterator<Item = (UnitTypeId, Span)> + '_ {
        self.prefix_views.iter().map(|(&ty, &span)| (ty, span))
    }

    pub(in crate::ssa) fn direct_callable_return_at(
        &self,
        caller: SourceToken,
        call: UnitExpressionId,
    ) -> Option<(
        SourceToken,
        &UnitFunctionInstanceKey,
        UnitPlannedCallableReturn,
    )> {
        let key = self.call_site(caller, call)?.dispatch_key()?;
        let factory = self.arena.existing_source(key)?;
        Some((factory, key, self.callable_return(factory)?))
    }

    pub(in crate::ssa) fn callable_return(
        &self,
        factory: SourceToken,
    ) -> Option<UnitPlannedCallableReturn> {
        self.returns.get(&factory).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lang_frontend::{
        lexer::lex,
        name_resolution::{SourceUnitInput, index_compilation_unit},
        parser::parse_file,
        source::SourceMap,
    };

    #[test]
    fn conflicting_call_route_keeps_original_and_does_not_reserve_dispatch() {
        let mut sources = SourceMap::new();
        let source = sources
            .add_source(
                "routes.ko",
                "fun first(): Int = 1\nfun second(): Int = 2\nfun root(): Int = first()",
            )
            .unwrap();
        let file = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
        assert!(file.diagnostics().is_empty());
        let inputs = [SourceUnitInput::memory_document(source, &file)];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        assert!(index.diagnostics().is_empty());
        let unit = index.source_units()[0].id();
        let (expression, span) = file
            .ast()
            .expressions()
            .iter()
            .find_map(|(id, node)| {
                matches!(node.payload(), Expression::Call { .. })
                    .then_some((UnitExpressionId::new(unit, id), node.span()))
            })
            .expect("original call");
        let resolved = |name| {
            let declaration = index
                .declarations()
                .iter()
                .find(|declaration| declaration.name() == name)
                .unwrap()
                .id();
            ResolvedUnitCallInstance {
                key: UnitFunctionInstanceKey {
                    target: UnitCallableTarget::Declaration(declaration),
                    type_arguments: Vec::new(),
                    static_self: None,
                    deinit: false,
                    callable_arguments: Vec::new(),
                },
                delegation: Vec::new(),
                dependent_owner_types: BTreeSet::new(),
            }
        };
        let root = resolved("root");
        let first = resolved("first");
        let second = resolved("second");
        let mut plan = UnitCallablePlan::default();
        let caller = plan.reserve_source(root.key(), span).unwrap();
        plan.record_checked_route(caller, expression, &first, false, span)
            .unwrap();

        // An identical revisit is allowed; it may not change the selected dispatch mode.
        plan.record_checked_route(caller, expression, &first, false, span)
            .unwrap();
        for conflict in [&first, &second] {
            assert_eq!(
                plan.record_checked_route(caller, expression, conflict, true, span),
                Err(lowering_error(LoweringErrorKind::InvalidModel, span))
            );
        }
        let recorded = plan.call_site(caller, expression).unwrap();
        assert_eq!(recorded.key(), first.key());
        assert_eq!(recorded.dispatch_key(), None);

        // Compare the entire plan including its arena, not just the route getter.
        let mut original = UnitCallablePlan::default();
        let caller = original.reserve_source(root.key(), span).unwrap();
        original
            .record_checked_route(caller, expression, &first, false, span)
            .unwrap();
        assert_eq!(plan, original);

        let declaration_of = |resolved: &ResolvedUnitCallInstance| match resolved.key().target() {
            UnitCallableTarget::Declaration(declaration) => declaration,
            _ => panic!("expected a named declaration"),
        };
        let owner = declaration_of(&root);
        let callee = declaration_of(&first);
        assert_eq!(
            plan.checked_registered_direct_source(owner, caller, expression, callee),
            None,
            "a resolved but nondispatching site cannot publish a source",
        );

        let mut dispatch_plan = UnitCallablePlan::default();
        let caller = dispatch_plan.reserve_source(root.key(), span).unwrap();
        let other = dispatch_plan.reserve_source(second.key(), span).unwrap();
        dispatch_plan
            .record_checked_route(caller, expression, &first, true, span)
            .unwrap();
        let callee_source = dispatch_plan.arena.existing_source(first.key()).unwrap();
        assert_eq!(
            dispatch_plan.checked_registered_direct_source(owner, caller, expression, callee),
            Some(callee_source),
        );
        assert_eq!(
            dispatch_plan.checked_registered_direct_source(owner, other, expression, callee),
            None,
        );
        assert_eq!(
            dispatch_plan.checked_registered_direct_source(
                owner,
                caller,
                expression,
                declaration_of(&second)
            ),
            None,
            "another registered callee is not the target of this call",
        );
    }
}
