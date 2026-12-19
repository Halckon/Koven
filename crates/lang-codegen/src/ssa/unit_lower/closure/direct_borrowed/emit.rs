//! Emit both predeclared call-local bodies through the normal Refine driver.
use super::*;
use crate::ssa::refine::{
    self, CallableRoute, DirectCaptureWorker, RefineBody, RefineInputs, RefineTypes,
};
use crate::ssa::unit_lower::{
    FunctionPlanBody, planned_body::PlannedBodyContext, symbol_references,
};
use lang_frontend::{ast::ItemId, ownership_checking::UnitLoweringFacts};

struct Body {
    id: FunctionId,
    source: SourceUnitId,
    token: SourceToken,
    function_item: Option<ItemId>,
    body: RefineBody,
    parameters: Vec<UnitSymbolId>,
    modes: Vec<ParameterMode>,
    return_type: UnitTypeId,
    span: Span,
    worker: Option<DirectCaptureWorker>,
    /// The worker instance's own type substitutions; the caller-owned thunk has none.
    substitutions: BTreeMap<UnitSymbolId, UnitTypeId>,
}

impl Declaration {
    pub(in crate::ssa::unit_lower) fn emit_pair<'a>(
        &self,
        site: Site,
        plans_by_key: &BTreeMap<&UnitFunctionInstanceKey, &FunctionPlan>,
        context: &PlannedBodyContext<'a>,
        module: &mut Module,
        types: &mut UnitTypeLowering,
    ) -> Result<Option<FoldCompanion<'a>>, LoweringError> {
        let missing = || lowering_error(LoweringErrorKind::MissingFact, self.layout.span);
        let worker = self.worker_route(site).ok_or_else(missing)?;
        let (caller, call) = site;
        let proof = context
            .source_plan
            .direct_capture_custody(caller, call, self.layout.thunk.expression)
            .ok_or_else(missing)?;
        let plan = plans_by_key.get(&proof.worker).ok_or_else(missing)?;
        if self.layout.worker != proof.worker {
            return Err(missing());
        }
        self.variant_body(plan, context, worker)?
            .emit(context, module, types, None)?;
        let mut companion = None;
        for hop in &self.hops {
            let helper = plans_by_key.get(&hop.key).ok_or_else(missing)?;
            let route = self.hop_route(site, hop.call).ok_or_else(missing)?;
            let folded = super::fold_iteration::facts(context, proof, plan, helper, hop.call);
            #[cfg(test)]
            if context.mixed_loop.is_some() {
                eprintln!(
                    "mixed-loop helper {:?}: private exact List iteration = {}",
                    helper.instance.key(),
                    folded.is_some()
                );
            }
            self.variant_body(helper, context, route)?.emit(
                context,
                module,
                types,
                folded
                    .as_ref()
                    .map(|row| &row.facts as &dyn UnitLoweringFacts),
            )?;
            if let Some(row) = folded
                && companion.replace(row).is_some()
            {
                return Err(lowering_error(
                    LoweringErrorKind::InvalidModel,
                    self.layout.span,
                ));
            }
        }

        Body {
            id: self.thunk,
            source: self.layout.thunk.expression.source_unit(),
            token: caller,
            function_item: None,
            body: RefineBody::Lambda(self.layout.thunk.clone()),
            parameters: self.layout.param_symbols.clone(),
            modes: self.layout.param_modes.clone(),
            return_type: self.layout.return_type,
            span: self.layout.span,
            worker: None,
            substitutions: BTreeMap::new(),
        }
        .emit(context, module, types, None)?;
        Ok(companion)
    }

    /// The private body of one ordinary function instance (the worker or a helper
    /// hop) whose callback formal is replaced by the capture loans.
    fn variant_body(
        &self,
        plan: &FunctionPlan,
        context: &PlannedBodyContext<'_>,
        route: DirectCaptureWorker,
    ) -> Result<Body, LoweringError> {
        let missing = || lowering_error(LoweringErrorKind::MissingFact, self.layout.span);
        let signature = crate::ssa::unit_plan::unit_callable_signature(
            context.typed,
            plan.instance.key().target(),
        )
        .ok_or_else(missing)?;
        // A trusted or range extension lowers its receiver as a leading shared formal.
        let extension = signature.extension_receiver_symbol().filter(|_| {
            signature.trusted_extension().is_some() || signature.range_extension().is_some()
        });
        if plan.id == route.worker
            || plan.receiver.is_some()
            || !plan.instance.key().callable_arguments().is_empty()
            || plan.instance.key().static_self().is_some()
            || crate::ssa::unit_plan::resolve_concrete_type(
                context.typed,
                signature.return_type(),
                plan.instance.substitutions(),
                None,
                self.layout.span,
            )
            .ok()
                != Some(plan.return_type)
            || extension
                .into_iter()
                .map(Some)
                .chain(signature.parameters().iter().map(|p| p.symbol()))
                .ne(plan.parameter_symbols.iter().copied().map(Some))
            || context.partial_resource.is_some()
            || context.loop_resource.is_some()
            || context
                .source_plan
                .scoped_worker(plan.instance.key())
                .is_some()
            || context
                .source_plan
                .has_pending_owned_calls(plan.instance.source_token())
            || context
                .source_plan
                .has_scoped_calls(plan.instance.source_token())
        {
            return Err(missing());
        }
        let body = match &plan.body {
            FunctionPlanBody::Expression(body) => RefineBody::Expression(*body),
            FunctionPlanBody::Block(body) => RefineBody::Block(*body),
        };
        Ok(Body {
            id: route.worker,
            source: plan.instance.source_unit(),
            token: plan.instance.source_token(),
            function_item: Some(plan.function_item),
            body,
            parameters: plan.parameter_symbols.clone(),
            modes: extension
                .map(|_| {
                    signature
                        .trusted_extension()
                        .map_or(ParameterMode::Borrow, |binding| binding.receiver_mode())
                })
                .into_iter()
                .chain(signature.parameters().iter().map(|p| p.mode()))
                .collect(),
            return_type: plan.return_type,
            span: plan.instance.span(),
            worker: Some(route),
            substitutions: plan.instance.substitutions().clone(),
        })
    }
}

impl Body {
    fn emit(
        self,
        context: &PlannedBodyContext<'_>,
        module: &mut Module,
        types: &mut UnitTypeLowering,
        private_hop: Option<&dyn UnitLoweringFacts>,
    ) -> Result<(), LoweringError> {
        let missing = || lowering_error(LoweringErrorKind::MissingFact, self.span);
        let parsed = context
            .parsed_by_source
            .get(self.source.index())
            .ok_or_else(missing)?;
        let while_scopes = context
            .while_scopes
            .get(self.source.index())
            .ok_or_else(missing)?;
        let references = symbol_references(context.names, self.source, Namespace::Value);
        let function = module.function(self.id).ok_or_else(missing)?;
        let entry = function.entry_block().ok_or_else(missing)?;
        let entities = function
            .block(entry)
            .ok_or_else(missing)?
            .parameters
            .clone();
        let inputs = RefineInputs {
            indexed_borrow_preparation: None,
            direct_capture_worker: self.worker,
            direct_capture_calls: None,
            when_resource: None,
            partial_resource: None,
            loop_resource: None,
            sources: context.sources,
            parsed,
            while_scopes,
            source_unit: self.source,
            names: context.names,
            typed: context.typed,
            owned: private_hop.unwrap_or(context.owned),
            owned_receiver_sequence_facts: None,
            single_receiver_receipts: None,
            single_receiver_facts: None,
            drop_index: context.drop_index.as_ref(),
            constant_owned: context.constant_owned,
            function_ids: context.function_ids,
            callable_returns: context.callable_returns,
            known_functions: context.known_functions,
            source_plan: context.source_plan,
            source_token: self.token,
            references: &references,
            function_item: self.function_item,
            body: self.body,
            return_type: self.return_type,
            receiver: None,
            parameters: self.parameters,
            modes: self.modes,
            span: self.span,
            substitutions: &self.substitutions,
            static_self: None,
            callables: &BTreeMap::new(),
            guarded_captures: None,
            previous_choices: None,
            mixed_owned_break: None,
            mixed_owned_wrapper: None,
            alternative_owned: None,
            rotating: None,
            views: context.callable_abi.views(),
            borrow_return: None,
            carrier_return: None,
        };
        if !matches!(refine::route(&inputs), CallableRoute::Refine) {
            return Err(lowering_error(
                LoweringErrorKind::UnsupportedNode,
                self.span,
            ));
        }
        refine::prepare_types(&inputs, types, module)?;
        let refine_types = RefineTypes {
            type_ids: types.type_ids(),
            heap_payloads: types.heap_payloads(),
            field_indices: types.field_indices(),
            enum_payloads: types.enum_payloads(),
            map_results: &module.map_results,
            nullable_maps: &module.nullable_maps,
            ssa_types: &module.types,
            scoped_owner_type: None,
        };
        let function = module
            .functions
            .get_mut(self.id.index())
            .filter(|f| f.id() == self.id)
            .ok_or_else(missing)?;
        refine::lower(&inputs, function, entry, &entities, &refine_types)
    }
}
