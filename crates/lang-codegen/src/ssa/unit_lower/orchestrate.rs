//! unit 实例规划、函数入口与完整 SSA module 组装。
use lang_frontend::ownership_checking::UnitLoweringFacts;

#[cfg(test)]
mod pr120_range_source_contract_tests;
#[cfg(test)]
mod pr120_verifier_diagnostics;
use super::*;
use crate::ssa::{refine::CallableRoute, unit_plan::ResolvedUnitCallInstance};
#[cfg(all(test, feature = "loan-observation-test-support"))]
pub(in crate::ssa) use pr120_verifier_diagnostics::observe_final_verifier;

/// 共享 lowering 只读取本轮事实；调用方必须先验证完整分析身份链。
pub(in crate::ssa) fn lower_unit_from_facts(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    constant_owned: Option<&ConstEnabledOwnedUnit>,
    entry: DeclarationId,
) -> Result<(Program, FunctionId), LoweringError> {
    lower_unit_impl(
        (sources, inputs),
        names,
        typed,
        owned,
        constant_owned,
        entry,
        #[cfg(test)]
        None,
    )
}

#[cfg(test)]
mod conditional_break_intake;
#[cfg(test)]
mod finite_owned_route;

#[cfg(test)]
mod local_nullable_intake;
#[cfg(test)]
mod pending_owned_intake;
mod root_set;
pub(super) use root_set::lower_process_display;
#[cfg(test)]
pub(in crate::ssa) use root_set::lower_roots;
use root_set::lower_unit_impl;

pub(crate) fn lower_prepared_resource_unit(
    view: &lang_frontend::ownership_checking::PreparedResourceRefineView<'_, '_>,
    entry: DeclarationId,
) -> Result<(Program, FunctionId), LoweringError> {
    let (program, roots) = lower_unit_roots_with_partial(
        (view.sources(), view.inputs()),
        view.names(),
        view.types(),
        view.ownership(),
        None,
        (&[entry], false),
        Some(view),
        None,
        #[cfg(test)]
        None,
    )?;
    let id = roots.get(&entry).copied().ok_or(LoweringError {
        kind: LoweringErrorKind::MissingFact,
        span: None,
    })?;
    Ok((program, id))
}

pub(crate) fn lower_prepared_loop_resource_unit(
    view: &lang_frontend::ownership_checking::PreparedLoopResourceRefineView<'_, '_>,
    entry: DeclarationId,
) -> Result<(Program, FunctionId), LoweringError> {
    let (program, roots) = lower_unit_roots_with_partial(
        (view.sources(), view.inputs()),
        view.names(),
        view.types(),
        view.ownership(),
        None,
        (&[entry], false),
        None,
        Some(view),
        #[cfg(test)]
        None,
    )?;
    let id = roots.get(&entry).copied().ok_or(LoweringError {
        kind: LoweringErrorKind::MissingFact,
        span: None,
    })?;
    Ok((program, id))
}

enum EitherCallerSet<'a, 'v, 'p: 'v> {
    Return(&'a lang_frontend::ownership_checking::PreparedResourceRefineView<'v, 'p>),
    Loop(&'a lang_frontend::ownership_checking::PreparedLoopResourceRefineView<'v, 'p>),
}
impl EitherCallerSet<'_, '_, '_> {
    fn contains(&self, item: &UnitItemId) -> bool {
        match self {
            Self::Return(view) => view.callers().contains_key(item),
            Self::Loop(view) => view.callers().contains_key(item),
        }
    }
}

// One assembly transaction for all roots; production still calls the singleton adapter.
fn lower_unit_roots_impl(
    source_inputs: (&SourceMap, &[SourceUnitInput<'_>]),
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    constant_owned: Option<&ConstEnabledOwnedUnit>,
    roots: (&[DeclarationId], bool),
    #[cfg(test)] capture: Option<&mut pr120_verifier_diagnostics::Capture>,
) -> Result<(Program, BTreeMap<DeclarationId, FunctionId>), LoweringError> {
    lower_unit_roots_with_partial(
        source_inputs,
        names,
        typed,
        owned,
        constant_owned,
        roots,
        None,
        None,
        #[cfg(test)]
        capture,
    )
}

#[allow(clippy::too_many_arguments)]
fn lower_unit_roots_with_partial(
    source_inputs: (&SourceMap, &[SourceUnitInput<'_>]),
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    constant_owned: Option<&ConstEnabledOwnedUnit>,
    roots: (&[DeclarationId], bool),
    partial_resource: Option<
        &lang_frontend::ownership_checking::PreparedResourceRefineView<'_, '_>,
    >,
    loop_resource: Option<
        &lang_frontend::ownership_checking::PreparedLoopResourceRefineView<'_, '_>,
    >,
    #[cfg(test)] capture: Option<&mut pr120_verifier_diagnostics::Capture>,
) -> Result<(Program, BTreeMap<DeclarationId, FunctionId>), LoweringError> {
    let (program, entries, _) = lower_unit_roots_with_display(
        source_inputs,
        names,
        typed,
        owned,
        constant_owned,
        (roots, None),
        partial_resource,
        loop_resource,
        #[cfg(test)]
        capture,
    )?;
    Ok((program, entries))
}

type LoweredRoots = (
    Program,
    BTreeMap<DeclarationId, FunctionId>,
    Option<FunctionId>,
);

#[allow(clippy::too_many_arguments)]
fn lower_unit_roots_with_display(
    source_inputs: (&SourceMap, &[SourceUnitInput<'_>]),
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    constant_owned: Option<&ConstEnabledOwnedUnit>,
    ((entries, top_level_only), display): (
        (&[DeclarationId], bool),
        Option<&ResolvedUnitCallInstance>,
    ),
    partial_resource: Option<
        &lang_frontend::ownership_checking::PreparedResourceRefineView<'_, '_>,
    >,
    loop_resource: Option<
        &lang_frontend::ownership_checking::PreparedLoopResourceRefineView<'_, '_>,
    >,
    #[cfg(test)] capture: Option<&mut pr120_verifier_diagnostics::Capture>,
) -> Result<LoweredRoots, LoweringError> {
    // The shared driver accepts a sealed query trait, which is implemented by
    // the raw ownership product as well as read-only adapters. Never route a
    // deferred resource to either normal Refine or Compatibility through it.
    if partial_resource.is_some() && loop_resource.is_some()
        || partial_resource.is_none()
            && loop_resource.is_none()
            && owned.deferred().iter().any(|fact| {
                fact.reason()
                    == lang_frontend::ownership_checking::OwnershipDeferredReason::ResourceLifetime
            })
    {
        return Err(LoweringError {
            kind: LoweringErrorKind::InvalidModel,
            span: None,
        });
    }
    #[cfg(test)]
    let branch_publication = crate::ssa::refine::branch_receipt::UnitPublication::begin();
    #[cfg(test)]
    let nested_publication = crate::ssa::refine::nested_receipt::UnitPublication::begin();
    #[cfg(test)]
    let bounded_publication = crate::ssa::refine::bounded_receipt::UnitPublication::begin();
    #[cfg(test)]
    let loop_publication = crate::ssa::refine::loop_receipt::UnitPublication::begin();
    #[cfg(test)]
    let fresh_loop_publication = crate::ssa::refine::fresh_loop_receipt::UnitPublication::begin();
    #[cfg(test)]
    let arm_loop_publication = crate::ssa::refine::arm_loop_receipt::UnitPublication::begin();
    #[cfg(test)]
    let single_publication = crate::ssa::refine::single_receipt::UnitPublication::begin();
    #[cfg(test)]
    let multi_publication = crate::ssa::refine::multi_receipt::UnitPublication::begin();
    #[cfg(test)]
    let aux_publication = crate::ssa::refine::aux_binding_receipt::UnitPublication::begin();
    #[cfg(test)]
    let distinct_aux_publication =
        crate::ssa::refine::distinct_aux_receipt::UnitPublication::begin();
    #[cfg(test)]
    let later_aux_publication = crate::ssa::refine::later_aux_receipt::UnitPublication::begin();
    #[cfg(test)]
    let auxiliary_sequence_publication =
        crate::ssa::refine::auxiliary_sequence_receipt::UnitPublication::begin();
    #[cfg(test)]
    let interleaved_aux_publication =
        crate::ssa::refine::interleaved_aux_receipt::UnitPublication::begin();
    #[cfg(test)]
    let multi_binding_publication =
        crate::ssa::refine::multi_binding_receipt::UnitPublication::begin();
    let (sources, inputs) = source_inputs;
    let parsed_by_source = super::super::lowering_support::parsed_by_source_unit(inputs, names)?;
    let while_scopes: Vec<crate::ssa::refine::WhileScopes> = (0..parsed_by_source.len())
        .map(|_| Default::default())
        .collect();
    let nullable_entry_returns =
        crate::ssa::provider::borrow_result::nullable_entry_return::Plans::collect_for_unit(
            &parsed_by_source,
            names,
            typed,
            owned,
        );
    let derived_returns = super::preflight::validate_ordinary(
        &parsed_by_source,
        names,
        typed,
        owned,
        nullable_entry_returns.as_ref(),
        true,
    )?;
    let instance_plan = if top_level_only {
        super::super::unit_plan::plan_unit_root_set_from_facts(
            &parsed_by_source,
            names,
            typed,
            owned,
            entries,
            MAX_UNIT_GENERIC_INSTANCES,
            true,
        )?
    } else {
        let [entry] = entries else {
            return Err(LoweringError {
                kind: LoweringErrorKind::InvalidModel,
                span: None,
            });
        };
        if let Some(display) = display {
            super::super::unit_plan::plan_process_display_from_facts(
                &parsed_by_source,
                names,
                typed,
                owned,
                *entry,
                MAX_UNIT_GENERIC_INSTANCES,
                display,
            )?
        } else {
            plan_unit_instances_from_facts(
                &parsed_by_source,
                names,
                typed,
                owned,
                *entry,
                MAX_UNIT_GENERIC_INSTANCES,
            )?
        }
    };
    #[cfg(feature = "d10-catalog-experiment")]
    let project_audit = crate::d10_project_audit::Pending::capture(&instance_plan, names, entries);
    let mut program = Program::default();
    let module_id = program.add_module("main");
    let module = program
        .module_mut(module_id)
        .expect("new unit module must exist");
    let super::planned_declarations::DeclaredUnit {
        mut types,
        function_ids,
        callable_returns,
        plans,
        source_plan,
        callable_abi,
        guarded_plans,
        previous_choices,
        mixed_owned_breaks,
        mixed_owned_wrappers,
        alternative_owned,
        rotating,
        callable_plans,
    } = super::planned_declarations::declare(
        module,
        &parsed_by_source,
        names,
        typed,
        owned,
        instance_plan,
    )?;

    let entry_ids = entries
        .iter()
        .map(|entry| {
            let id = function_ids
                .get(&UnitFunctionInstanceKey::for_entry(*entry))
                .copied()
                .ok_or(LoweringError {
                    kind: LoweringErrorKind::MissingFact,
                    span: None,
                })?;
            Ok((*entry, id))
        })
        .collect::<Result<BTreeMap<_, _>, LoweringError>>()?;
    let known_functions = callable_abi.known_functions(&function_ids, &source_plan);
    let non_null_use_spans = super::planned_body::non_null_use_spans(typed, &parsed_by_source)?;

    let guarded_captures = closure::guarded_layout::refine_captures(&guarded_plans)?;
    let previous_choice_callers =
        closure::previous_choice_preflight::index(&previous_choices, &plans)?;
    if let Some((expected, owns)) = partial_resource
        .map(|view| (view.callers().len(), EitherCallerSet::Return(view)))
        .or_else(|| loop_resource.map(|view| (view.callers().len(), EitherCallerSet::Loop(view))))
    {
        let mut consumers = std::collections::BTreeSet::new();
        for plan in &plans {
            let item = UnitItemId::new(plan.instance.source_unit(), plan.function_item);
            if owns.contains(&item) && !consumers.insert(item) {
                return Err(lowering_error(
                    LoweringErrorKind::InvalidModel,
                    plan.instance.span(),
                ));
            }
        }
        if consumers.len() != expected {
            return Err(LoweringError {
                kind: LoweringErrorKind::MissingFact,
                span: None,
            });
        }
    }
    let body_context = super::planned_body::PlannedBodyContext {
        partial_resource: partial_resource.map(|view| view.callers()),
        loop_resource: loop_resource.map(|view| view.callers()),
        sources,
        parsed_by_source: &parsed_by_source,
        while_scopes: &while_scopes,
        non_null_use_spans: &non_null_use_spans,
        names,
        typed,
        owned,
        owned_receiver_sequence_facts: Default::default(),
        single_receiver_receipts: Default::default(),
        single_receiver_facts: Default::default(),
        drop_index: Some(crate::ssa::refine::RefineDropIndex::with_preflight_returns(
            nullable_entry_returns,
            derived_returns,
        )),
        constant_owned,
        function_ids: &function_ids,
        callable_returns: &callable_returns,
        known_functions: &known_functions,
        source_plan: &source_plan,
        callable_abi: &callable_abi,
        callable_plans: &callable_plans,
        guarded_captures: &guarded_captures,
        previous_choices: &previous_choice_callers,
        mixed_owned_breaks: &mixed_owned_breaks,
        mixed_owned_wrappers: &mixed_owned_wrappers,
        alternative_owned: &alternative_owned,
        rotating: &rotating,
    };
    for plan in plans {
        body_context.emit(module, &mut types, plan)?;
    }
    let thunks = callable_plans
        .values()
        .map(|plan| (plan, false))
        .chain(guarded_plans.values().map(|arm| (&arm.plan, true)))
        .chain(
            previous_choices
                .values()
                .flat_map(|(_, plans)| plans)
                .map(|plan| (plan, false)),
        );
    let thunks = thunks.chain(
        alternative_owned
            .values()
            .flat_map(|pair| &pair.plans)
            .map(|plan| (plan, false)),
    );
    let thunks = thunks.chain(
        rotating
            .values()
            .flat_map(|plan| &plan.thunks)
            .map(|plan| (plan, false)),
    );
    let thunks = thunks.chain(
        mixed_owned_wrappers
            .values()
            .flat_map(|pair| &pair.plans)
            .map(|plan| (plan, false)),
    );
    let thunks = thunks.chain(
        mixed_owned_breaks
            .values()
            .flat_map(|pair| &pair.plans)
            .map(|plan| (plan, false)),
    );
    for (plan, guarded) in thunks {
        emit_thunk(&body_context, module, &mut types, plan, guarded)?;
    }

    for arm in guarded_plans.values() {
        arm.verify_body(module)?;
    }

    #[cfg(test)]
    crate::ssa::refine::fresh_loop_receipt::before_final_verifier(&mut program);
    #[cfg(test)]
    crate::ssa::refine::arm_loop_receipt::before_final_verifier(&mut program);
    let verification = verify_program(&program);
    #[cfg(test)]
    pr120_verifier_diagnostics::record_final_probe(&program, &verification);
    #[cfg(test)]
    if let Some(capture) = capture {
        capture.observe(
            &program,
            &verification,
            (sources, names, typed, owned),
            &function_ids,
            &types,
            &source_plan,
        );
    }
    verification.map_err(|_| LoweringError {
        kind: LoweringErrorKind::InvalidModel,
        span: None,
    })?;
    if let Some(ssa) = program.module(module_id)
        && ssa.scoped_owning_callable_type().is_some()
    {
        crate::ssa::verify::scoped_effects::certify_source_packs(ssa).map_err(|_| {
            LoweringError {
                kind: LoweringErrorKind::UnsupportedNode,
                span: None,
            }
        })?;
    }
    #[cfg(feature = "d10-catalog-experiment")]
    if let Some(audit) = project_audit {
        audit.finish(&program, &function_ids, owned);
    }
    #[cfg(test)]
    branch_publication.commit();
    #[cfg(test)]
    nested_publication.commit();
    #[cfg(test)]
    bounded_publication.commit();
    #[cfg(test)]
    loop_publication.commit();
    #[cfg(test)]
    fresh_loop_publication.commit();
    #[cfg(test)]
    arm_loop_publication.commit();
    #[cfg(test)]
    single_publication.commit();
    #[cfg(test)]
    multi_publication.commit();
    #[cfg(test)]
    aux_publication.commit();
    #[cfg(test)]
    distinct_aux_publication.commit();
    #[cfg(test)]
    later_aux_publication.commit();
    #[cfg(test)]
    auxiliary_sequence_publication.commit();
    #[cfg(test)]
    interleaved_aux_publication.commit();
    #[cfg(test)]
    multi_binding_publication.commit();
    let formatter = display
        .map(|route| {
            function_ids.get(route.key()).copied().ok_or(LoweringError {
                kind: LoweringErrorKind::MissingFact,
                span: None,
            })
        })
        .transpose()?;
    Ok((program, entry_ids, formatter))
}

// A selected concrete plan keeps its source token, wrapper expression and thunk ID.
pub(super) fn emit_thunk(
    context: &super::planned_body::PlannedBodyContext<'_>,
    module: &mut crate::ssa::model::Module,
    types: &mut super::type_lower::UnitTypeLowering,
    plan: &closure::CallablePlan,
    guarded: bool,
) -> Result<(), LoweringError> {
    let parsed = context.parsed_by_source[plan.source_unit.index()];
    let references = symbol_references(context.names, plan.source_unit, Namespace::Value);
    let refine_callables = closure::refine_callables(context.callable_plans, plan.thunk);
    let entry = module.functions[plan.thunk.index()]
        .entry_block()
        .expect("planned unit closure thunk has entry");
    let entities = module.functions[plan.thunk.index()]
        .block(entry)
        .expect("entry block exists")
        .parameters
        .clone();
    let inputs = crate::ssa::refine::RefineInputs {
        partial_resource: None,
        loop_resource: None,
        sources: context.sources,
        parsed,
        while_scopes: &context.while_scopes[plan.source_unit.index()],
        source_unit: plan.source_unit,
        names: context.names,
        typed: context.typed,
        owned: context.owned,
        owned_receiver_sequence_facts: None,
        single_receiver_receipts: None,
        single_receiver_facts: None,
        drop_index: None,
        constant_owned: context.constant_owned,
        function_ids: context.function_ids,
        callable_returns: context.callable_returns,
        known_functions: context.known_functions,
        source_plan: context.source_plan,
        source_token: plan.source_token,
        references: &references,
        function_item: None,
        body: crate::ssa::refine::RefineBody::Lambda(closure::refine_thunk(plan)),
        return_type: plan.return_type,
        receiver: None,
        parameters: plan.parameter_symbols.clone(),
        modes: plan.parameter_modes.clone(),
        span: plan.span,
        substitutions: &plan.substitutions,
        static_self: plan.static_self,
        callables: &refine_callables,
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
    if !matches!(crate::ssa::refine::route(&inputs), CallableRoute::Refine) {
        return Err(lowering_error(
            LoweringErrorKind::UnsupportedNode,
            plan.span,
        ));
    }
    crate::ssa::refine::prepare_types(&inputs, types, module)?;
    let function = module
        .functions
        .get_mut(plan.thunk.index())
        .expect("planned unit closure thunk exists");
    let refine_types = crate::ssa::refine::RefineTypes {
        type_ids: types.type_ids(),
        heap_payloads: types.heap_payloads(),
        field_indices: types.field_indices(),
        enum_payloads: types.enum_payloads(),
        map_results: &module.map_results,
        nullable_maps: &module.nullable_maps,
        ssa_types: &module.types,
        scoped_owner_type: None,
    };
    let result = crate::ssa::refine::lower(&inputs, function, entry, &entities, &refine_types);
    if guarded && result.is_err() {
        return Err(lowering_error(LoweringErrorKind::InvalidModel, plan.span));
    }
    result
}
