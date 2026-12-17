//! Re-elaborate implicit formatter bodies from confirmed source-level execution facts.

use crate::{
    name_resolution::{
        CompilationUnitNames, DeclarationId, SourceUnitInput, ValidatedCompilationUnitNames,
    },
    ownership_checking::CompilationUnitOwnership,
    source::{SourceMap, Span},
    type_checking::{
        CompilationUnitTypeError, CompilationUnitTypes, CompletedUnitCalls, TypeEnvironment,
        UnitCallableTarget, UnitTypeId, check_types_with_completed_calls,
    },
};

/// Complete canonical body types for implicit Display calls reached by the selected ownership
/// capability. A replacement is a fresh typed product and must undergo admission and ownership
/// again. The provisional ownership product is never valid for that replacement.
pub fn complete_unit_display_types(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &CompilationUnitTypes,
    owned: &CompilationUnitOwnership,
) -> Result<Option<CompilationUnitTypes>, CompilationUnitTypeError> {
    complete_display_types(sources, inputs, names.names(), environment, typed, owned)
}

/// Prepare a replacement typed unit, never a lowering view. The replacement
/// still needs ordinary type admission, new ownership and checked resource intake.
pub fn complete_partial_resource_display_types(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &crate::type_checking::ValidatedCompilationUnitTypes,
    owned: &CompilationUnitOwnership,
) -> Result<Option<CompilationUnitTypes>, CompilationUnitTypeError> {
    let raw = typed.types();
    if !raw.is_compatible_with_raw(sources, inputs, names.names(), environment)
        || !owned.matches_raw_types(raw)
    {
        return Err(CompilationUnitTypeError::MismatchedSignatures);
    }
    if !owned.can_complete_partial_resource_display(typed) {
        return Ok(None);
    }
    recheck_display_roots(
        sources,
        inputs,
        names.names(),
        environment,
        raw,
        owned,
        None,
    )
}

/// Recheck with the selected process signature's concrete formatter as an implicit body root.
/// The receiver type id belongs to a top-level signature, established before body completion.
pub fn complete_process_display_types(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &CompilationUnitTypes,
    owned: &CompilationUnitOwnership,
    entry: DeclarationId,
) -> Result<Option<CompilationUnitTypes>, CompilationUnitTypeError> {
    let Some(root) = process_root(names, typed, entry) else {
        return Ok(None);
    };
    complete_display_types_with_root(
        sources,
        inputs,
        names.names(),
        environment,
        typed,
        owned,
        Some(root),
    )
}

fn process_root(
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    entry: DeclarationId,
) -> Option<(UnitTypeId, UnitCallableTarget, Span)> {
    let callable = typed.signatures().declaration(entry)?.callable()?;
    let result = typed.process_result_display(names, callable.return_type())?;
    let requirement = typed.direct_process_display_requirement(result)?;
    Some((result.error, requirement, callable.name_span()))
}

/// Complete only the selected process formatter on a sealed resource view.
/// The new types must pass fresh ownership and resource admission before use.
pub fn complete_resource_process_display_types(
    view: &crate::ownership_checking::PreparedResourceRefineView<'_, '_>,
    environment: &TypeEnvironment,
    entry: DeclarationId,
) -> Result<Option<CompilationUnitTypes>, CompilationUnitTypeError> {
    let Some(root) = process_root(view.names(), view.types(), entry) else {
        return Ok(None);
    };
    if !view.types().is_compatible_with_raw(
        view.sources(),
        view.inputs(),
        view.names().names(),
        environment,
    ) {
        return Err(CompilationUnitTypeError::MismatchedSignatures);
    }
    recheck_display_roots(
        view.sources(),
        view.inputs(),
        view.names().names(),
        environment,
        view.types(),
        view.ownership(),
        Some(root),
    )
}

pub(super) fn complete_display_types(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &CompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &CompilationUnitTypes,
    owned: &CompilationUnitOwnership,
) -> Result<Option<CompilationUnitTypes>, CompilationUnitTypeError> {
    complete_display_types_with_root(sources, inputs, names, environment, typed, owned, None)
}

fn complete_display_types_with_root(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &CompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &CompilationUnitTypes,
    owned: &CompilationUnitOwnership,
    process_display: Option<(UnitTypeId, UnitCallableTarget, Span)>,
) -> Result<Option<CompilationUnitTypes>, CompilationUnitTypeError> {
    if !super::unit_display_completion_kernel::display_completion_identity_valid_by(
        || typed.is_compatible_with_raw(sources, inputs, names, environment),
        || owned.matches_raw_types(typed),
    ) {
        return Err(CompilationUnitTypeError::MismatchedSignatures);
    }
    if !super::unit_display_completion_kernel::display_completion_eligible_by(
        || typed.has_valid_type_facts(),
        || owned.diagnostics().is_empty(),
        || owned.deferred().is_empty(),
        || typed.has_valid_basic_types(),
        || owned.has_constant_control_facts(),
    ) {
        return Ok(None);
    }
    recheck_display_roots(
        sources,
        inputs,
        names,
        environment,
        typed,
        owned,
        process_display,
    )
}

fn recheck_display_roots(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &CompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &CompilationUnitTypes,
    owned: &CompilationUnitOwnership,
    process_display: Option<(UnitTypeId, UnitCallableTarget, Span)>,
) -> Result<Option<CompilationUnitTypes>, CompilationUnitTypeError> {
    let display = owned
        .interpolation_evaluations()
        .iter()
        .filter(|evaluation| evaluation.completes())
        .filter_map(|evaluation| Some((evaluation.operand(), evaluation.requirement()?)))
        .collect::<std::collections::BTreeMap<_, _>>();
    if display.is_empty() && process_display.is_none() {
        return Ok(None);
    }
    let explicit = typed
        .calls()
        .iter()
        .map(|call| call.expression())
        .filter(|&call| {
            super::unit_display_completion_kernel::should_include_explicit_call_by(
                owned.call_site_was_entered(call),
                || owned.call_may_dispatch(call),
            )
        })
        .collect();
    check_types_with_completed_calls(
        sources,
        inputs,
        names,
        environment,
        Some(&CompletedUnitCalls {
            explicit,
            display,
            process_display,
        }),
    )
    .map(Some)
}
