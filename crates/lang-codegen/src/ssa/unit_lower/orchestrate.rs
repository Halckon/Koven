//! unit 实例规划、函数入口与完整 SSA module 组装。
use lang_frontend::ownership_checking::UnitLoweringFacts;

pub(super) mod mixed_loop;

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
mod ordinary_identity;
#[cfg(test)]
mod pending_owned_intake;
#[cfg(test)]
pub(in crate::ssa) use ordinary_identity::lower_private_identity;
pub(super) use ordinary_identity::try_lower_identity;
mod root_set;
pub(super) use root_set::lower_process_display;
#[cfg(test)]
pub(in crate::ssa) use root_set::lower_roots;
use root_set::lower_unit_impl;

pub(crate) fn lower_prepared_resource_unit(
    view: &lang_frontend::ownership_checking::PreparedResourceRefineView<'_, '_>,
    entry: DeclarationId,
    test: bool,
    display: Option<&ResolvedUnitCallInstance>,
) -> Result<(Program, FunctionId, Option<FunctionId>), LoweringError> {
    // A sealed Unit-wide when proof needs one concrete lowering consumer,
    // even when the selected entry never calls it. Only entry is launched.
    // Keep the existing caller-root supplementation for tests.
    let mut entries = vec![entry];
    if test || view.when_resource().is_some() || view.nullable_lexical_resource().is_some() {
        let owns = EitherCallerSet::Return(view);
        for decl in view.names().names().index().declarations() {
            let item = UnitItemId::new(decl.source_unit(), decl.root());
            if decl.id() != entry && owns.contains(&item) {
                entries.push(decl.id());
            }
        }
    }
    let (program, roots, formatter) = lower_unit_roots_with_display(
        (view.sources(), view.inputs()),
        view.names(),
        view.types(),
        view.ownership(),
        None,
        ((&entries, test), display),
        Some(view),
        None,
        None,
        None,
        #[cfg(test)]
        None,
        None,
    )?;
    let id = roots.get(&entry).copied().ok_or(LoweringError {
        kind: LoweringErrorKind::MissingFact,
        span: None,
    })?;
    Ok((program, id, formatter))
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
        None,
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

pub(crate) fn lower_prepared_mixed_loop_unit(
    source_inputs: (&SourceMap, &[SourceUnitInput<'_>]),
    names: &ValidatedCompilationUnitNames,
    typed: &lang_frontend::type_checking::ValidatedCompilationUnitTypes,
    owned: &lang_frontend::ownership_checking::CompilationUnitOwnership,
    final_types: &lang_frontend::type_checking::UnitFinalTypeReceipt,
    proof: &lang_frontend::ownership_checking::MixedLoopCleanupProof,
    entry: DeclarationId,
) -> Result<(Program, FunctionId), LoweringError> {
    let invalid = || LoweringError {
        kind: LoweringErrorKind::InvalidModel,
        span: None,
    };
    // Freeze a single provider for the whole invocation, including ordinal indexes.
    let scoped = proof.scoped_facts(typed, final_types, owned);
    let selected =
        mixed_loop::Selection::checked(names, typed, owned, scoped.as_ref(), final_types, proof)
            .ok_or_else(invalid)?;
    let (program, roots) = lower_unit_roots_with_partial(
        source_inputs,
        names,
        typed.types(),
        selected.facts(),
        None,
        (&[entry], false),
        None,
        None,
        Some(selected),
        None,
        #[cfg(test)]
        None,
    )?;
    Ok((program, *roots.get(&entry).ok_or_else(invalid)?))
}

enum EitherCallerSet<'a, 'v, 'p: 'v> {
    Return(&'a lang_frontend::ownership_checking::PreparedResourceRefineView<'v, 'p>),
    Loop(&'a lang_frontend::ownership_checking::PreparedLoopResourceRefineView<'v, 'p>),
}
impl EitherCallerSet<'_, '_, '_> {
    fn contains(&self, item: &UnitItemId) -> bool {
        match self {
            Self::Return(view) => {
                view.callers().contains_key(item)
                    || view
                        .when_resource()
                        .is_some_and(|row| row.callable() == *item)
                    || view
                        .nullable_lexical_resource()
                        .is_some_and(|row| row.callable() == *item)
            }
            Self::Loop(view) => view.callers().contains_key(item),
        }
    }
}

/// Multi-root lowering for C ABI library exports (top-level monomorphic roots only).
pub(crate) fn lower_owned_unit_c_library_roots(
    unit: &lang_frontend::ownership_checking::OwnedCompilationUnitView<'_, '_>,
    entries: &[DeclarationId],
) -> Result<(Program, BTreeMap<DeclarationId, FunctionId>), LoweringError> {
    lower_unit_roots_impl(
        (unit.sources(), unit.inputs()),
        unit.names(),
        unit.types(),
        unit.ownership(),
        None,
        (entries, true),
        #[cfg(test)]
        None,
    )
}

/// Multi-root lowering for C ABI library exports from a const-owned compilation unit.
pub(crate) fn lower_const_owned_unit_c_library_roots(
    unit: &lang_frontend::ownership_checking::ConstOwnedCompilationUnitView<'_, '_>,
    entries: &[DeclarationId],
) -> Result<(Program, BTreeMap<DeclarationId, FunctionId>), LoweringError> {
    lower_unit_roots_impl(
        (unit.sources(), unit.inputs()),
        unit.names(),
        unit.types(),
        unit.ownership(),
        Some(unit.constant_ownership()),
        (entries, true),
        #[cfg(test)]
        None,
    )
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
    mixed_loop: Option<mixed_loop::Selection<'_>>,
    indexed: Option<(
        &lang_frontend::type_checking::UnitFinalTypeReceipt,
        &lang_frontend::ownership_checking::ValidatedCompilationUnitOwnership,
    )>,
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
        mixed_loop,
        indexed,
        #[cfg(test)]
        capture,
        None,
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
    (roots, display): ((&[DeclarationId], bool), Option<&ResolvedUnitCallInstance>),
    partial_resource: Option<
        &lang_frontend::ownership_checking::PreparedResourceRefineView<'_, '_>,
    >,
    loop_resource: Option<
        &lang_frontend::ownership_checking::PreparedLoopResourceRefineView<'_, '_>,
    >,
    mixed_loop: Option<mixed_loop::Selection<'_>>,
    indexed: Option<(
        &lang_frontend::type_checking::UnitFinalTypeReceipt,
        &lang_frontend::ownership_checking::ValidatedCompilationUnitOwnership,
    )>,
    #[cfg(test)] capture: Option<&mut pr120_verifier_diagnostics::Capture>,
    identity: Option<crate::ssa::unit_plan::ordinary_identity_candidate::WorklistRequest>,
) -> Result<LoweredRoots, LoweringError> {
    // The shared driver accepts a sealed query trait, which is implemented by
    // the raw ownership product as well as read-only adapters. Never route a
    // deferred resource to either normal Refine or Compatibility through it.
    let mixed_experiment = mixed_loop.is_some();
    if mixed_experiment
        && (partial_resource.is_some() || loop_resource.is_some() || constant_owned.is_some())
        || partial_resource.is_some() && loop_resource.is_some()
        || partial_resource.is_none()
            && loop_resource.is_none()
            && !mixed_experiment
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
    let (entries, top_level_only) = roots;
    let indexed_preparation = indexed
        .map(|(final_types, owned)| {
            if top_level_only
                || mixed_experiment
                || partial_resource.is_some()
                || loop_resource.is_some()
                || constant_owned.is_some()
            {
                return Err(LoweringError {
                    kind: LoweringErrorKind::InvalidModel,
                    span: None,
                });
            }
            owned
                .checked_indexed_local_pair(typed, final_types)
                .ok_or(LoweringError {
                    kind: LoweringErrorKind::MissingFact,
                    span: None,
                })
        })
        .transpose()?;
    if let Some(selection) = mixed_loop {
        if top_level_only {
            return Err(LoweringError {
                kind: LoweringErrorKind::InvalidModel,
                span: None,
            });
        }
        selection.validate_site(owned, typed)?;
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
    // Only this combination can need the private direct-callback proof.
    // Otherwise preserve the original preflight position and diagnostics.
    let preflight_needs_callback_plan = !owned.borrow_results().bindings().is_empty()
        && owned.captures().iter().any(|capture| {
            capture.borrow_kind() == Some(lang_frontend::ownership_checking::LoanKind::Exclusive)
        });
    let early_preflight = if preflight_needs_callback_plan {
        None
    } else {
        Some(super::preflight::validate_ordinary(
            &parsed_by_source,
            names,
            typed,
            (owned, Some(owned.drops())),
            (nullable_entry_returns.as_ref(), indexed_preparation),
            true,
            &super::borrow_result::IndependentCallbackBodies::default(),
        )?)
    };
    let plan_ordinary = || {
        if let Some(request) = identity {
            return ordinary_identity::plan(
                (&parsed_by_source, names, typed, owned),
                (entries, top_level_only),
                request,
                partial_resource.is_some()
                    || loop_resource.is_some()
                    || constant_owned.is_some()
                    || mixed_experiment
                    || indexed.is_some()
                    || display.is_some(),
            );
        }
        // Only the sealed resource-when process route may add a proof
        // consumer to ordinary instance planning; admission stays singleton.
        let resource_when_roots = entries.len() > 1
            && partial_resource.is_some_and(|view| {
                view.when_resource().is_some() || view.nullable_lexical_resource().is_some()
            });
        if indexed_preparation.is_some()
            || (top_level_only && display.is_some())
            || resource_when_roots
        {
            return super::super::unit_plan::plan_unit_root_set_inner(
                &parsed_by_source,
                names,
                typed,
                owned,
                entries,
                MAX_UNIT_GENERIC_INSTANCES,
                top_level_only,
                display,
                indexed_preparation,
                None,
            );
        }
        let normal = if top_level_only {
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
        Ok::<_, LoweringError>(normal)
    };
    let instance_plan = plan_ordinary()?;
    let indexed_route = indexed
        .map(|(final_types, owned)| {
            instance_plan
                .ordinary_local_indexed_borrow_route(typed, final_types, owned)
                .ok_or(LoweringError {
                    kind: LoweringErrorKind::MissingFact,
                    span: None,
                })
        })
        .transpose()?;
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
        direct_borrowed,
        callable_plans,
    } = super::planned_declarations::declare(
        module,
        &parsed_by_source,
        names,
        typed,
        owned,
        instance_plan,
    )?;

    // Scoped loop facts restore the selected source's drop rows as a block.
    // An ordinary direct callback in that source must not use those rows as
    // its original cleanup proof. Callbacks in other sources retain raw rows.
    if let Some(call) = mixed_loop.and_then(|selection| {
        direct_borrowed
            .keys()
            .map(|&(_, call)| call)
            .find(|&call| selection.restores_source_of(call))
    }) {
        let span = parsed_by_source
            .get(call.source_unit().index())
            .and_then(|parsed| parsed.ast().expressions().get(call.expression()).ok())
            .map(|node| node.span());
        return Err(LoweringError {
            kind: LoweringErrorKind::UnsupportedNode,
            span,
        });
    }

    let derived_returns = match early_preflight {
        Some(derived) => derived,
        None => {
            // Private declarations authorize only their own nested body, not
            // the call/argument syntax or an enclosing borrow transition.
            let mut callbacks = super::borrow_result::IndependentCallbackBodies::default();
            for (&(caller, call), declaration) in &direct_borrowed {
                let route = declaration
                    .worker_route((caller, call))
                    .ok_or(LoweringError {
                        kind: LoweringErrorKind::MissingFact,
                        span: None,
                    })?;
                let proof = source_plan
                    .direct_capture_custody(caller, call, route.formation)
                    .ok_or(LoweringError {
                        kind: LoweringErrorKind::MissingFact,
                        span: None,
                    })?;
                callbacks.add(&parsed_by_source, route.formation, proof, owned)?;
            }
            super::preflight::validate_ordinary(
                &parsed_by_source,
                names,
                typed,
                (owned, Some(owned.drops())),
                (nullable_entry_returns.as_ref(), indexed_preparation),
                true,
                &callbacks,
            )?
        }
    };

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
        .map(|view| {
            (
                view.callers().len()
                    + usize::from(view.when_resource().is_some())
                    + usize::from(view.nullable_lexical_resource().is_some()),
                EitherCallerSet::Return(view),
            )
        })
        .or_else(|| loop_resource.map(|view| (view.callers().len(), EitherCallerSet::Loop(view))))
    {
        let mut consumers = std::collections::BTreeSet::new();
        for plan in &plans {
            let item = UnitItemId::new(plan.instance.source_unit(), plan.function_item);
            if owns.contains(&item)
                && (!consumers.insert(item)
                    || partial_resource
                        .and_then(|view| view.nullable_lexical_resource())
                        .is_some_and(|row| {
                            row.callable() == item && plan.instance.key().is_specialized()
                        }))
            {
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
    let mut direct_capture_calls = crate::ssa::refine::DirectCaptureCalls::new();
    for (&(caller, call), declaration) in &direct_borrowed {
        let variant = declaration
            .worker_route((caller, call))
            .ok_or(LoweringError {
                kind: LoweringErrorKind::MissingFact,
                span: None,
            })?;
        direct_capture_calls
            .entry(caller)
            .or_default()
            .insert(call, variant);
    }
    if let Some(selection) = mixed_loop {
        selection.validate_instances(&plans)?;
    }
    let body_context = super::planned_body::PlannedBodyContext {
        indexed_route: indexed_route.as_ref(),
        mixed_loop,
        nullable_lexical_resource: partial_resource
            .and_then(|view| view.nullable_lexical_resource()),
        when_resource: partial_resource.and_then(|view| view.when_resource()),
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
        direct_capture_calls: &direct_capture_calls,
        callable_abi: &callable_abi,
        callable_plans: &callable_plans,
        guarded_captures: &guarded_captures,
        previous_choices: &previous_choice_callers,
        mixed_owned_breaks: &mixed_owned_breaks,
        mixed_owned_wrappers: &mixed_owned_wrappers,
        alternative_owned: &alternative_owned,
        rotating: &rotating,
    };
    let mut fold_companions = BTreeMap::<_, closure::direct_borrowed::FoldCompanion<'_>>::new();
    if !direct_borrowed.is_empty() {
        let plans_by_key = plans
            .iter()
            .map(|plan| (plan.instance.key(), plan))
            .collect::<BTreeMap<_, _>>();
        for (&site, declaration) in &direct_borrowed {
            let emitted =
                declaration.emit_pair(site, &plans_by_key, &body_context, module, &mut types);
            #[cfg(test)]
            if mixed_loop.is_some()
                && let Err(error) = &emitted
            {
                eprintln!("mixed-loop private callback variant failed at {site:?}: {error:?}");
            }
            if let Some(row) = emitted? {
                use std::collections::btree_map::Entry;
                match fold_companions.entry(row.function()) {
                    Entry::Vacant(entry) => {
                        entry.insert(row);
                    }
                    Entry::Occupied(entry) if entry.get().same_helper(&row) => {}
                    Entry::Occupied(_) => {
                        return Err(lowering_error(LoweringErrorKind::InvalidModel, row.span()));
                    }
                }
            }
        }
    }
    for plan in plans {
        #[cfg(test)]
        let (ordinary_id, ordinary_key) = (plan.id, plan.instance.key().clone());
        let companion = fold_companions.remove(&plan.id);
        let emitted = body_context.emit(module, &mut types, plan, companion.as_ref());
        #[cfg(test)]
        if mixed_loop.is_some()
            && !direct_borrowed.is_empty()
            && let Err(error) = &emitted
        {
            eprintln!(
                "mixed-loop ordinary body {ordinary_id:?} ({ordinary_key:?}) failed: {error:?}"
            );
        }
        emitted?;
    }
    if let Some(row) = fold_companions.values().next() {
        return Err(lowering_error(LoweringErrorKind::InvalidModel, row.span()));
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
    for (&(caller, call), declaration) in &direct_borrowed {
        let caller_id = source_plan
            .source(caller)
            .and_then(|key| function_ids.get(key))
            .copied()
            .ok_or(LoweringError {
                kind: LoweringErrorKind::MissingFact,
                span: None,
            })?;
        declaration.verify_emitted(module, (caller, call), caller_id)?;
    }

    #[cfg(test)]
    crate::ssa::refine::fresh_loop_receipt::before_final_verifier(&mut program);
    #[cfg(test)]
    crate::ssa::refine::arm_loop_receipt::before_final_verifier(&mut program);
    let verified = crate::ssa::verify::verify_program_for_lowering(&program);
    let verification = verified.as_ref().map(|_| ()).map_err(Clone::clone);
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
    if let Some(request) = identity {
        let _replay = ordinary_identity::verify_actual_identity(
            verified.as_ref().map_err(|_| LoweringError {
                kind: LoweringErrorKind::InvalidModel,
                span: None,
            })?,
            &source_plan,
            &function_ids,
            &callable_plans,
            request.authored(),
        )?;
        #[cfg(test)]
        {
            drop(verified);
            _replay.exercise_mutations(&mut program);
        }
    }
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
        indexed_borrow_preparation: None,
        direct_capture_worker: None,
        direct_capture_calls: None,
        nullable_lexical_resource: None,
        when_resource: None,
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
        function_owner: None,
        body: crate::ssa::refine::RefineBody::Lambda(closure::refine_thunk(plan)),
        return_type: plan.return_type,
        receiver: closure::receiver_capture::thunk_receiver(context.names, context.typed, plan),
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
        stored_callables: context.callable_abi.stored(),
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
    #[cfg(test)]
    if result.is_ok() {
        super::compatibility_census::generated_routes::completed(
            super::compatibility_census::generated_routes::Kind::PlannedThunk,
            plan.thunk,
            function,
            &inputs,
        );
    }
    #[cfg(feature = "project-route-observation-test-support")]
    if result.is_ok() {
        super::generated_source_identity::project::generated(
            crate::project_route_observation::ProjectSourceRole::PlannedThunk,
            plan.thunk,
            function,
            &inputs,
        );
    }
    result
}

// The production driver must supply a successful ordinary Unit validation.
// A raw ownership result (including a staged diagnostic) is not admissible.
pub(crate) fn lower_prepared_local_indexed_unit(
    source_inputs: (&SourceMap, &[SourceUnitInput<'_>]),
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &lang_frontend::ownership_checking::ValidatedCompilationUnitOwnership,
    final_types: &lang_frontend::type_checking::UnitFinalTypeReceipt,
    entry: DeclarationId,
) -> Result<(Program, FunctionId), LoweringError> {
    let (program, roots) = lower_unit_roots_with_partial(
        source_inputs,
        names,
        typed,
        owned.ownership(),
        None,
        (&[entry], false),
        None,
        None,
        None,
        Some((final_types, owned)),
        #[cfg(test)]
        None,
    )?;
    Ok((
        program,
        *roots.get(&entry).ok_or(LoweringError {
            kind: LoweringErrorKind::MissingFact,
            span: None,
        })?,
    ))
}
