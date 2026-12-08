//! Shared private ownership analysis; public capability gates remain distinct.
use super::{
    CompilationUnitOwnership, OwnershipBindingKind, OwnershipCheckingError,
    UnitOwnershipBindingDescriptor, capture, contracts, dataflow,
};
use crate::{
    name_resolution::ValidatedCompilationUnitNames, type_checking::ValidatedCompilationUnitTypes,
};
use crate::{
    name_resolution::{CompilationUnitNames, SourceUnitInput, UnitSymbolId},
    source::{SourceMap, Span},
    type_checking::{CompilationUnitTypes, ParameterMode, TypeEnvironment, UnitCallableSignature},
};
use std::collections::BTreeMap;

/// Strict 与 recovery 共用算法；任何调用均先复核真实身份，不借宿主授予资格。
pub(super) fn analyze(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &CompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &CompilationUnitTypes,
    constant_control: bool,
) -> Result<CompilationUnitOwnership, OwnershipCheckingError> {
    #[cfg(feature = "d10-catalog-experiment")]
    {
        analyze_inner(sources, inputs, names, environment, typed, constant_control)
            .map(|(owned, _, _, _, _, _, _, _, _)| owned)
    }
    #[cfg(not(feature = "d10-catalog-experiment"))]
    {
        analyze_inner(sources, inputs, names, environment, typed, constant_control)
    }
}

#[cfg(feature = "d10-catalog-experiment")]
pub(super) use analyze_inner as analyze_with_catalog;
#[cfg(feature = "d10-catalog-experiment")]
type AnalysisOutput = (
    CompilationUnitOwnership,
    Vec<super::d10_catalog_experiment::Pending>,
    Vec<super::d10_catalog_experiment::LoopPending>,
    Vec<super::d10_catalog_experiment::NestedPending>,
    Vec<super::d10_catalog_experiment::DualNestedPending>,
    Vec<super::d10_catalog_experiment::AfterChildPending>,
    Vec<super::d10_catalog_experiment::WrappedDualPending>,
    Vec<super::d10_catalog_experiment::WrappedAfterChildPending>,
    Vec<super::d10_catalog_experiment::SplitSourcePending>,
);
#[cfg(not(feature = "d10-catalog-experiment"))]
type AnalysisOutput = CompilationUnitOwnership;

pub(super) fn analyze_inner(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &CompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &CompilationUnitTypes,
    constant_control: bool,
) -> Result<AnalysisOutput, OwnershipCheckingError> {
    analyze_inner_with_policy(
        sources,
        inputs,
        names,
        environment,
        typed,
        AnalysisPolicy {
            constant_control,
            #[cfg(test)]
            finite_route: super::finite_route::TestPolicy::Normal,
            select_nested: !constant_control,
            stage_indexed_local: false,
            publish_indexed_local: false,
        },
        None,
    )
}

pub(super) struct AnalysisPolicy {
    pub(super) constant_control: bool,
    #[cfg(test)]
    pub(super) finite_route: super::finite_route::TestPolicy,
    pub(super) select_nested: bool,
    pub(super) stage_indexed_local: bool,
    pub(super) publish_indexed_local: bool,
}

pub(super) fn analyze_inner_with_policy(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &CompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &CompilationUnitTypes,
    policy: AnalysisPolicy,
    mixed_loop: Option<&super::super::mixed_loop_cleanup::Capture>,
) -> Result<AnalysisOutput, OwnershipCheckingError> {
    let AnalysisPolicy {
        constant_control,
        #[cfg(test)]
            finite_route: finite_policy,
        select_nested,
        stage_indexed_local,
        publish_indexed_local,
    } = policy;
    if !typed.is_compatible_with_raw(sources, inputs, names, environment) {
        return Err(OwnershipCheckingError::MismatchedCompilationUnitTypes);
    }

    let marker_reader = (select_nested && !constant_control)
        .then(|| dataflow::drop_planner::nested_shared::select_unit(inputs, names, typed))
        .flatten();
    use dataflow::drop_planner::nullable_recurrence;
    let nullable_recurrence = (!constant_control && select_nested)
        .then(|| nullable_recurrence::select_unique(inputs, names, typed))
        .flatten();
    let bindings = collect_bindings(inputs, names, typed)?;
    let call_argument_contracts = contracts::collect_call_argument_contracts(inputs, names, typed)?;
    let call_receiver_contracts = contracts::collect_call_receiver_contracts(inputs, names, typed)?;
    let capture = capture::analyze(inputs, names, typed)?;
    let closure_inputs = dataflow::ClosureInputs::new(
        &capture.captures,
        &capture.closures,
        &capture.transferabilities,
    )
    .with_named_direct(!constant_control)
    .with_rotation((!constant_control).then_some(dataflow::rotation_candidate::Request::Ordinary));

    let closure_inputs = closure_inputs.with_marker_reader(marker_reader.clone());
    let closure_inputs = closure_inputs.with_nullable_recurrence(nullable_recurrence.as_ref());
    let closure_inputs = closure_inputs
        .with_mixed_loop(mixed_loop)
        .with_indexed_local_probe(stage_indexed_local)
        .with_indexed_local_publication(publish_indexed_local);
    let mut dataflow = dataflow::analyze(
        sources,
        inputs,
        names,
        typed,
        constant_control,
        &bindings,
        dataflow::CallInputs::new(&call_argument_contracts, &call_receiver_contracts),
        closure_inputs,
        #[cfg(test)]
        finite_policy,
    )?;
    if let Some(candidate) = dataflow.conditional_break_pending.take() {
        match candidate.validate_raw(&dataflow, typed) {
            Ok(candidate) => dataflow.conditional_break_pending = Some(candidate),
            Err(original) => dataflow.diagnostics.push(original),
        }
    }

    let marker_residual = match dataflow::drop_planner::nested_shared::take_residual_obstruction(
        marker_reader.as_ref(),
        &dataflow,
    ) {
        Some((original, true)) => Some(original),
        Some((original, false)) => {
            dataflow.diagnostics.insert(0, original);
            None
        }
        None => None,
    };
    suppress_failed_execution_facts(&mut dataflow, typed);

    #[cfg(feature = "d10-catalog-experiment")]
    let catalogs = std::mem::take(&mut dataflow.catalogs);
    #[cfg(feature = "d10-catalog-experiment")]
    let loop_catalogs = std::mem::take(&mut dataflow.loop_catalogs);
    #[cfg(feature = "d10-catalog-experiment")]
    let nested_catalogs = std::mem::take(&mut dataflow.nested_catalogs);
    #[cfg(feature = "d10-catalog-experiment")]
    let dual_nested_catalogs = std::mem::take(&mut dataflow.dual_nested_catalogs);
    #[cfg(feature = "d10-catalog-experiment")]
    let after_child_catalogs = std::mem::take(&mut dataflow.after_child_catalogs);
    #[cfg(feature = "d10-catalog-experiment")]
    let wrapped_dual_catalogs = std::mem::take(&mut dataflow.wrapped_dual_catalogs);
    #[cfg(feature = "d10-catalog-experiment")]
    let wrapped_after_child_catalogs = std::mem::take(&mut dataflow.wrapped_after_child_catalogs);
    #[cfg(feature = "d10-catalog-experiment")]
    let split_source_catalogs = std::mem::take(&mut dataflow.split_source_catalogs);
    let pending = dataflow.conditional_break_pending.take();
    let alternate_cleanup_selected =
        pending.is_some() || marker_residual.is_some() || nullable_recurrence.is_some();
    let owned = CompilationUnitOwnership::new(
        typed,
        bindings.into_values().collect(),
        call_argument_contracts,
        call_receiver_contracts,
        capture,
        dataflow,
    );
    let owned = if let Some(pending) = pending {
        match pending.audit_residual(owned) {
            Ok(checked) => checked,
            Err((diagnostic, rejected)) => rejected_after_pending(*rejected, typed, diagnostic),
        }
    } else {
        owned
    };

    let owned = if let Some(original) = marker_residual {
        let mut owned = owned;
        if !owned.has_valid_ownership_model() {
            dataflow::drop_planner::nested_shared::veto_invalid_residual(marker_reader.as_ref());
        }
        // The checked residual is not a whole execution product for the
        // selected scope. Keep only the packet and standard diagnostic view.
        use dataflow::drop_planner::nested_shared;
        let receipt = marker_reader.as_ref().and_then(|request| {
            nested_shared::finish_unit(Some(request), std::slice::from_ref(&original), typed, true);
            nested_shared::take_receipt(request.clone())
        });
        if let Some(receipt) = receipt.filter(|receipt| {
            !crate::ownership_checking::UnitLoweringFacts::requires_named_owned_body(
                &owned,
                receipt.item(),
            )
        }) {
            owned.scoped_nested = Some(std::sync::Arc::new(receipt));
            owned
        } else {
            rejected_after_pending(owned, typed, original)
        }
    } else {
        owned
    };

    // No alternate body is published on rejected or incomplete Units.
    let mut owned = owned;
    // These named cleanup routes require their own ordinary post-product gates.
    // The bounded resource retry may not adopt their potentially partitioned residue.
    if alternate_cleanup_selected || !owned.nested_ranges.is_empty() {
        owned.prepared_partial_resources.clear();
        owned.prepared_loop_resources.clear();
    }
    if !owned.nested_ranges.is_empty() && !owned.has_valid_ownership_model() {
        owned.nested_ranges.clear();
    }
    if let Some(request) = nullable_recurrence
        && let Some(sealed) = request.seal(&owned, typed)
    {
        owned.nullable_owned_loop = Some(sealed);
    }
    dataflow::drop_planner::nested_shared::finish_unit(
        marker_reader.as_ref(),
        owned.diagnostics(),
        typed,
        owned.deferred().is_empty(),
    );
    #[cfg(feature = "d10-catalog-experiment")]
    {
        Ok((
            owned,
            catalogs,
            loop_catalogs,
            nested_catalogs,
            dual_nested_catalogs,
            after_child_catalogs,
            wrapped_dual_catalogs,
            wrapped_after_child_catalogs,
            split_source_catalogs,
        ))
    }
    #[cfg(not(feature = "d10-catalog-experiment"))]
    {
        Ok(owned)
    }
}

pub(super) fn collect_bindings(
    inputs: &[SourceUnitInput<'_>],
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
) -> Result<BTreeMap<UnitSymbolId, UnitOwnershipBindingDescriptor>, OwnershipCheckingError> {
    let mut bindings = BTreeMap::new();
    for declaration in typed.signatures().declarations() {
        if let Some(callable) = declaration.callable() {
            collect_callable_bindings(callable, names, &mut bindings)?;
        }
        if let Some(nominal) = declaration.nominal() {
            for callable in nominal.members().iter().chain(nominal.companion_members()) {
                collect_callable_bindings(callable, names, &mut bindings)?;
            }
        }
    }
    for (symbol, mode) in typed.body_parameter_modes() {
        let span = unit_symbol_span(names, *symbol)?;
        insert_binding(
            names,
            &mut bindings,
            UnitOwnershipBindingDescriptor::new(*symbol, binding_kind(*mode), span),
        )?;
    }
    for plan in typed.diagnostic_sequential_iterations() {
        for symbol in plan.binding().symbols() {
            insert_binding(
                names,
                &mut bindings,
                UnitOwnershipBindingDescriptor::new(
                    symbol,
                    binding_kind(plan.delivery()),
                    unit_symbol_span(names, symbol)?,
                ),
            )?;
        }
    }
    // 全表逐项复核真实 For；不从未选择 AST 创建 required roots。
    for plan in typed.diagnostic_map_iterations() {
        let source = names
            .index()
            .source_units()
            .iter()
            .find(|source| source.id() == plan.statement().source_unit());
        let parsed = source
            .and_then(|source| {
                inputs
                    .iter()
                    .find(|input| input.source_id() == source.source_id())
            })
            .map(|input| input.parsed());
        if parsed.is_none_or(|parsed| {
            !crate::type_checking::map_iteration_validation::validate_unit_map_iteration_facts(
                parsed,
                names,
                typed,
                plan.statement(),
                Some(plan),
                typed.diagnostic_sequential_iteration(plan.statement()),
            )
        }) {
            return Err(OwnershipCheckingError::InvalidMapIteration {
                source_unit: Some(plan.statement().source_unit().index()),
                statement: plan.statement().statement().index(),
            });
        }
        for symbol in plan.bindings() {
            insert_binding(
                names,
                &mut bindings,
                UnitOwnershipBindingDescriptor::new(
                    symbol,
                    OwnershipBindingKind::Shared,
                    unit_symbol_span(names, symbol)?,
                ),
            )?;
        }
    }
    Ok(bindings)
}

fn collect_callable_bindings(
    callable: &UnitCallableSignature,
    names: &CompilationUnitNames,
    bindings: &mut BTreeMap<UnitSymbolId, UnitOwnershipBindingDescriptor>,
) -> Result<(), OwnershipCheckingError> {
    if let Some(symbol) = callable.extension_receiver_symbol() {
        insert_binding(
            names,
            bindings,
            UnitOwnershipBindingDescriptor::new(
                symbol,
                OwnershipBindingKind::Shared,
                unit_symbol_span(names, symbol)?,
            ),
        )?;
    }
    for parameter in callable.parameters() {
        let Some(symbol) = parameter.symbol() else {
            continue;
        };
        insert_binding(
            names,
            bindings,
            UnitOwnershipBindingDescriptor::new(
                symbol,
                binding_kind(parameter.mode()),
                parameter.span(),
            ),
        )?;
    }
    Ok(())
}

fn insert_binding(
    names: &CompilationUnitNames,
    bindings: &mut BTreeMap<UnitSymbolId, UnitOwnershipBindingDescriptor>,
    descriptor: UnitOwnershipBindingDescriptor,
) -> Result<(), OwnershipCheckingError> {
    let symbol = descriptor.symbol();
    unit_symbol_span(names, symbol)?;
    if bindings.insert(symbol, descriptor).is_some() {
        return Err(OwnershipCheckingError::DuplicateUnitBinding {
            source_unit: symbol.source_unit().index(),
            symbol: symbol.symbol().index(),
        });
    }
    Ok(())
}

fn unit_symbol_span(
    names: &CompilationUnitNames,
    symbol: UnitSymbolId,
) -> Result<Span, OwnershipCheckingError> {
    names
        .source_units()
        .get(symbol.source_unit().index())
        .and_then(|source| source.resolution().symbols().get(symbol.symbol().index()))
        .map(|symbol| symbol.span())
        .ok_or(OwnershipCheckingError::InvalidUnitSymbol {
            source_unit: symbol.source_unit().index(),
            symbol: symbol.symbol().index(),
        })
}

const fn binding_kind(mode: ParameterMode) -> OwnershipBindingKind {
    match mode {
        ParameterMode::Value => OwnershipBindingKind::Owned,
        ParameterMode::Borrow => OwnershipBindingKind::Shared,
        ParameterMode::Inout => OwnershipBindingKind::Exclusive,
    }
}

/// 建立 source-qualified compilation-unit ownership recovery product。
///
/// 当前发布 callable parameter bindings、call argument contracts、普通 call 与 intrinsic
/// container 的 loan/value deliveries、receiver loan/delivery 与 `StaticSelf` conditional delivery、
/// intrinsic Rc effects、constructor ordered delivery/root obligations、closure
/// capture/formation/Transferability，以及完整 body-local ASAP drop facts。
/// recovery product 可能携带诊断或显式 deferred drop 边界；调用 [`CompilationUnitOwnership::validate`]
/// 后才获得 codegen 可消费的 view。
pub fn check_compilation_unit_ownership(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &ValidatedCompilationUnitTypes,
) -> Result<CompilationUnitOwnership, OwnershipCheckingError> {
    analyze(
        sources,
        inputs,
        names.names(),
        environment,
        typed.types(),
        false,
    )
}

pub(in crate::ownership_checking) fn check_with_mixed_loop_capture(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &ValidatedCompilationUnitTypes,
    capture: &super::super::mixed_loop_cleanup::Capture,
    publish_indexed_local: bool,
) -> Result<CompilationUnitOwnership, OwnershipCheckingError> {
    let output = analyze_inner_with_policy(
        sources,
        inputs,
        names.names(),
        environment,
        typed.types(),
        AnalysisPolicy {
            constant_control: false,
            #[cfg(test)]
            finite_route: super::finite_route::TestPolicy::Normal,
            select_nested: true,
            stage_indexed_local: publish_indexed_local,
            publish_indexed_local,
        },
        Some(capture),
    )?;
    #[cfg(feature = "d10-catalog-experiment")]
    let output = output.0;
    Ok(output)
}

/// 同一 producer 的诊断入口；上游资格在产物中继承，constant control 仍为普通保守遍历。
pub(crate) fn check_compilation_unit_ownership_recovering(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &CompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &CompilationUnitTypes,
) -> Result<CompilationUnitOwnership, OwnershipCheckingError> {
    analyze(sources, inputs, names, environment, typed, false)
}

/// A failed pending proof cannot leak optimistic execution facts. Keep the
/// already collected recovery metadata; reconstruct through the ordinary
/// initializer with a rejected raw outcome and no runtime facts.
fn rejected_after_pending(
    rejected: CompilationUnitOwnership,
    typed: &CompilationUnitTypes,
    diagnostic: crate::diagnostic::Diagnostic,
) -> CompilationUnitOwnership {
    let mut raw = dataflow::Analysis::rejected(diagnostic);
    suppress_failed_execution_facts(&mut raw, typed);
    CompilationUnitOwnership::new(
        typed,
        rejected.bindings,
        rejected.call_argument_contracts,
        rejected.call_receiver_contracts,
        Default::default(),
        raw,
    )
}

/// Shared raw recovery gate; breaking off a pending transaction must not
/// expose the optimistic execution facts collected while its diagnostic was held.
fn suppress_failed_execution_facts(
    dataflow: &mut dataflow::Analysis,
    typed: &CompilationUnitTypes,
) {
    if !dataflow.diagnostics.is_empty()
        || !typed.has_valid_type_facts()
        || dataflow.deferred.iter().any(|fact| {
            fact.reason()
                == crate::ownership_checking::OwnershipDeferredReason::RecursiveClosureCapture
        })
    {
        #[cfg(feature = "d10-catalog-experiment")]
        dataflow.catalogs.clear();
        #[cfg(feature = "d10-catalog-experiment")]
        dataflow.loop_catalogs.clear();
        #[cfg(feature = "d10-catalog-experiment")]
        dataflow.nested_catalogs.clear();
        #[cfg(feature = "d10-catalog-experiment")]
        dataflow.dual_nested_catalogs.clear();
        #[cfg(feature = "d10-catalog-experiment")]
        dataflow.after_child_catalogs.clear();
        #[cfg(feature = "d10-catalog-experiment")]
        dataflow.wrapped_dual_catalogs.clear();
        #[cfg(feature = "d10-catalog-experiment")]
        dataflow.wrapped_after_child_catalogs.clear();
        #[cfg(feature = "d10-catalog-experiment")]
        dataflow.split_source_catalogs.clear();
        // Usually empty already at this point; a late pending receipt veto
        // must also discard entered calls and origins collected speculatively.
        if !dataflow.diagnostics.is_empty() || !typed.has_valid_type_facts() {
            dataflow.callable_provenance = Default::default();
        }
        dataflow.pending_owned_aborts.clear();
        dataflow.formed_owned_locals.clear();
        dataflow.receiver_facts.clear();
        dataflow.conditional_receiver_deliveries.clear();
        dataflow.loans.clear();
        dataflow.loan_action_observations.clear();
        dataflow.direct_call_loan_ends.clear();
        dataflow.temporary_argument_unwinds = Default::default();
        dataflow.string_clone_loan_ends.clear();
        dataflow.borrow_call_handoffs.clear();
        dataflow.borrow_call_transports.clear();
        dataflow.conditional_range_seals.clear();
        dataflow.paired_range_retirements.clear();
        dataflow.return_borrow_retirements.clear();
        dataflow.borrow_binding_transports.clear();
        dataflow.borrow_forward_transports.clear();
        dataflow.borrow_call_prefix_ends.clear();
        dataflow.exclusive_call_prefix_ends.clear();
        dataflow.receiver_call_prefix_ends.clear();
        dataflow.receiver_call_return_ends.clear();
        dataflow.value_deliveries.clear();
        dataflow.rc_effects.clear();
        dataflow.construction_plans.clear();
        dataflow.non_null_assertions.clear();
        dataflow.nullable_whens.clear();
        dataflow.ownership_primitives.clear();
        dataflow.field_replacements.clear();
        dataflow.drops.clear();
        dataflow.conditional_receiver_drops.clear();
    }
}
