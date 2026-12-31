//! Prepared exact ordinary RCB08 and narrow writer worklists to the real lowering pipeline.
use super::*;
use crate::ssa::unit_plan::{
    UnitInstancePlan,
    direct_owned_field::{nominate, ordinary_plan},
};
use lang_frontend::ownership_checking::OwnedCompilationUnitView;

pub(super) fn accept_plan(
    plan: UnitInstancePlan,
    entries: &[DeclarationId],
    top_level_only: bool,
    other_route: bool,
) -> Result<UnitInstancePlan, LoweringError> {
    let invalid = || LoweringError {
        kind: LoweringErrorKind::InvalidModel,
        span: None,
    };
    let caller = match (
        plan.direct_owned_field_caller(),
        plan.narrow_writer_caller(),
    ) {
        (Some(caller), None) | (None, Some(caller)) => caller,
        _ => return Err(invalid()),
    };
    if other_route || top_level_only || entries != [caller] {
        return Err(invalid());
    }
    Ok(plan)
}

#[cfg(test)]
pub(in crate::ssa::unit_lower) fn lower(
    view: &OwnedCompilationUnitView<'_, '_>,
    request: crate::ssa::unit_plan::direct_owned_field::Request,
) -> Result<(Program, FunctionId), LoweringError> {
    let complete = crate::ssa::unit_plan::direct_owned_field::complete_plan(view, request)?;
    lower_plan(view, request.caller, complete.plan)
}

pub(in crate::ssa::unit_lower) fn try_lower(
    view: &OwnedCompilationUnitView<'_, '_>,
    entry: DeclarationId,
) -> Result<Option<(Program, FunctionId)>, LoweringError> {
    if !view.has_final_type_receipt() {
        return Ok(None);
    }
    let Some(authority) = nominate(view, entry) else {
        return Ok(None);
    };
    let plan = ordinary_plan(view, authority)?;
    lower_plan(view, entry, plan).map(Some)
}

pub(in crate::ssa::unit_lower) fn try_lower_narrow_writer(
    view: &OwnedCompilationUnitView<'_, '_>,
    entry: DeclarationId,
) -> Result<Option<(Program, FunctionId)>, LoweringError> {
    let Some(plan) = crate::ssa::unit_plan::narrow_writer_wrapper::prepare(view, entry)? else {
        return Ok(None);
    };
    lower_plan(view, entry, plan).map(Some)
}

fn lower_plan(
    view: &OwnedCompilationUnitView<'_, '_>,
    caller: DeclarationId,
    plan: UnitInstancePlan,
) -> Result<(Program, FunctionId), LoweringError> {
    let narrow = plan.narrow_writer_caller().is_some();
    let (program, roots, _) = lower_unit_roots_with_display(
        (view.sources(), view.inputs()),
        view.names(),
        view.types(),
        view.ownership(),
        None,
        ((&[caller], false), None),
        None,
        None,
        None,
        None,
        #[cfg(test)]
        None,
        #[cfg(test)]
        None,
        None,
        Some(plan),
    )?;
    let entry = roots.get(&caller).copied().ok_or(LoweringError {
        kind: LoweringErrorKind::MissingFact,
        span: None,
    })?;
    if narrow
        && !program
            .module(entry.module())
            .and_then(|module| module.function(entry))
            .is_some_and(|function| function.narrow_writer.is_some())
    {
        return Err(LoweringError {
            kind: LoweringErrorKind::InvalidModel,
            span: None,
        });
    }
    Ok((program, entry))
}
