//! Complete the selected formatter before entering the ordinary native pipeline.
use lang_frontend::analysis::complete_process_display_types;

use super::*;

pub(super) fn complete_selected<'a>(
    snapshot: &'a UnitNameSnapshot,
    environment: &TypeEnvironment,
    selection: UnitEntrySelection<'_>,
    checked: &CheckedUnit<'a>,
) -> Result<(Option<CheckedUnit<'a>>, NativeUnitEntry), UnitBuildError> {
    let typed = checked.types();
    let owned = match &checked.products {
        CheckedProducts::Basic { owned, .. } => Some(owned.ownership()),
        CheckedProducts::Constant { owned, .. } => Some(owned.ownership()),
        CheckedProducts::PreparedResource { .. }
        | CheckedProducts::PreparedLoopResource { .. }
        | CheckedProducts::PreparedMixedLoop { .. } => None,
    };
    let names = checked.names;
    let inputs = snapshot.inputs();
    let entry = select_unit_entry(selection, &inputs, names, typed)?;
    if let (
        UnitEntrySelection::Test {
            resource_sources: Some(sources),
            ..
        },
        CheckedProducts::PreparedResource { typed, owned },
    ) = (selection, &checked.products)
        && sources.user_pair.is_some()
    {
        let view = prepared_resource_refine_view(
            snapshot.sources(),
            &inputs,
            names,
            environment,
            typed,
            owned,
        )
        .map_err(|_| UnitBuildError::IncompleteOwnership)?
        .ok_or(UnitBuildError::IncompleteOwnership)?;
        if let Some(completed) = lang_frontend::analysis::complete_resource_process_display_types(
            &view,
            environment,
            entry.declaration(),
        )
        .map_err(UnitBuildError::Type)?
        {
            let checked = check_typed_unit(
                snapshot,
                names,
                environment,
                completed,
                ResourceIntake::Project(sources),
                None,
            )?;
            return Ok((Some(checked), entry));
        }
    }
    if let Some(owned) = owned
        && let Some(completed) = complete_process_display_types(
            snapshot.sources(),
            &inputs,
            names,
            environment,
            typed,
            owned,
            entry.declaration(),
        )
        .map_err(UnitBuildError::Type)?
    {
        let checked = check_typed_unit(
            snapshot,
            names,
            environment,
            completed,
            ResourceIntake::Disabled,
            None,
        )?;
        return Ok((Some(checked), entry));
    }
    Ok((None, entry))
}

pub(super) type CheckedAttempt<'a> =
    std::ops::ControlFlow<Box<CompilationUnitTypes>, CheckedUnit<'a>>;

// The first pass can only request new types. Always rerun ownership and the
// host-specific gate, and never reuse the provisional shadow verdict.
pub(super) fn check_typed_unit<'a>(
    snapshot: &'a UnitNameSnapshot,
    names: &'a ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: CompilationUnitTypes,
    intake: ResourceIntake<'_>,
    mut shadow: Option<&mut crate::ownership_shadow::ShadowSlot>,
) -> Result<CheckedUnit<'a>, UnitBuildError> {
    match check_typed_unit_once(
        snapshot,
        names,
        environment,
        typed,
        intake,
        shadow.as_deref_mut(),
        true,
    )? {
        CheckedAttempt::Continue(checked) => Ok(checked),
        CheckedAttempt::Break(completed) => match check_typed_unit_once(
            snapshot,
            names,
            environment,
            *completed,
            intake,
            shadow,
            false,
        )? {
            CheckedAttempt::Continue(checked) => Ok(checked),
            CheckedAttempt::Break(_) => Err(UnitBuildError::IncompleteOwnership),
        },
    }
}
