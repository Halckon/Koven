//! Prepared ordinary-route exclusivity at the existing planned-body boundary.
//! Predicates stay in their original order relative to other route selection.
use super::*;

pub(super) fn prepared_exclusivity(
    context: &PlannedBodyContext<'_>,
    plan: &FunctionPlan,
    partial: Option<&lang_frontend::ownership_checking::PreparedPartialResource>,
    [nullable, when, loop_resource, mixed, indexed, scoped]: [bool; 6],
) -> Result<(bool, bool), LoweringError> {
    let guarded = partial.is_some_and(|proof| proof.guarded_complementary().is_some());
    let prepared = nullable || when || partial.is_some() || loop_resource || mixed;
    if (nullable || guarded)
        && (when
            || (nullable && partial.is_some())
            || loop_resource
            || mixed
            || indexed
            || scoped
            || (guarded && context.constant_owned.is_some())
            || plan.instance.key().is_specialized())
    {
        return Err(lowering_error(
            LoweringErrorKind::InvalidModel,
            plan.instance.span(),
        ));
    }
    Ok((guarded, prepared))
}

pub(super) fn fold_exclusivity<'a>(
    fold: Option<&'a closure::direct_borrowed::FoldCompanion<'_>>,
    plan: &FunctionPlan,
    competing: bool,
) -> Result<Option<&'a dyn UnitLoweringFacts>, LoweringError> {
    fold.map(|companion| {
        if competing {
            return Err(lowering_error(
                LoweringErrorKind::InvalidModel,
                plan.instance.span(),
            ));
        }
        companion
            .for_plan(plan)
            .ok_or_else(|| lowering_error(LoweringErrorKind::InvalidModel, plan.instance.span()))
    })
    .transpose()
}

pub(super) fn prepared_worker_exclusivity(
    context: &PlannedBodyContext<'_>,
    plan: &FunctionPlan,
    item: UnitItemId,
    prepared: bool,
    scoped: bool,
) -> Result<(), LoweringError> {
    if prepared
        && (scoped
            || context
                .owned
                .nullable_owned_loop(context.typed, item)
                .is_some()
            || context.owned.scoped_nested_callable(item).is_some()
            || context
                .owned
                .conditional_break(context.typed, item)
                .is_some()
            || closure::rotating_outer::checked_shared::selected(
                context.owned,
                context.typed,
                &plan.instance,
            )
            .is_some()
            || context.owned.requires_named_owned_body(item))
    {
        return Err(lowering_error(
            LoweringErrorKind::InvalidModel,
            plan.instance.span(),
        ));
    }
    Ok(())
}

pub(super) fn guarded_caller_exclusivity(
    guarded: bool,
    span: Span,
    competing: [bool; 7],
) -> Result<(), LoweringError> {
    if guarded && competing.into_iter().any(|present| present) {
        return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
    }
    Ok(())
}
