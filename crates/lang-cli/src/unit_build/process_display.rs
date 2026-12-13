//! Complete the selected formatter before entering the ordinary native pipeline.
use lang_frontend::analysis::complete_process_display_types;

use super::*;

pub(super) fn complete_selected<'a>(
    snapshot: &'a UnitNameSnapshot,
    environment: &TypeEnvironment,
    selection: UnitEntrySelection<'_>,
    checked: CheckedUnit<'a>,
) -> Result<(CheckedUnit<'a>, NativeUnitEntry), UnitBuildError> {
    let (typed, owned) = match &checked.products {
        CheckedProducts::Basic { typed, owned, .. } => (typed.types(), Some(owned.ownership())),
        CheckedProducts::Constant { typed, owned } => (typed.types(), Some(owned.ownership())),
        CheckedProducts::PreparedResource { typed, .. }
        | CheckedProducts::PreparedLoopResource { typed, .. }
        | CheckedProducts::PreparedMixedLoop { typed, .. } => (typed.types(), None),
    };
    let names = checked.names;
    let inputs = snapshot.inputs();
    let entry = select_unit_entry(selection, &inputs, names, typed)?;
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
        return Ok((checked, entry));
    }
    Ok((checked, entry))
}
