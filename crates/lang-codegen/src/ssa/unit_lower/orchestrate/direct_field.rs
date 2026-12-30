//! Private exact ordinary RCB08 worklist to the real lowering pipeline.
use super::*;
use crate::ssa::unit_plan::{
    UnitInstancePlan,
    direct_owned_field::{Request, complete_plan},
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

pub(in crate::ssa::unit_lower) fn lower(
    view: &OwnedCompilationUnitView<'_, '_>,
    request: Request,
) -> Result<(Program, FunctionId), LoweringError> {
    let complete = complete_plan(view, request)?;
    let (program, roots, _) = lower_unit_roots_with_display(
        (view.sources(), view.inputs()),
        view.names(),
        view.types(),
        view.ownership(),
        None,
        ((&[request.caller], false), None),
        None,
        None,
        None,
        None,
        None,
        None,
        Some(complete.plan),
    )?;
    let entry = roots.get(&request.caller).copied().ok_or(LoweringError {
        kind: LoweringErrorKind::MissingFact,
        span: None,
    })?;
    Ok((program, entry))
}
