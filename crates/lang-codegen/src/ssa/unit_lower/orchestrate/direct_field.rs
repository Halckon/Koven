//! Private exact ordinary RCB08 worklist to the real lowering pipeline.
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
    let field = plan
        .callable_plan()
        .direct_owned_field_probe()
        .ok_or_else(invalid)?;
    if other_route || top_level_only || entries != [field.source.caller] {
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

fn lower_plan(
    view: &OwnedCompilationUnitView<'_, '_>,
    caller: DeclarationId,
    plan: UnitInstancePlan,
) -> Result<(Program, FunctionId), LoweringError> {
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
        None,
        Some(plan),
    )?;
    let entry = roots.get(&caller).copied().ok_or(LoweringError {
        kind: LoweringErrorKind::MissingFact,
        span: None,
    })?;
    Ok((program, entry))
}
