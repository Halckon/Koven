//! Physical callable descriptors passed into Refine.
use super::*;

pub(in crate::ssa::unit_lower) fn refine_callables(
    plans: &BTreeMap<CallablePlanKey, CallablePlan>,
    scope: FunctionId,
) -> BTreeMap<UnitExpressionId, crate::ssa::refine::RefineCallable> {
    plans
        .values()
        .filter(|plan| plan.scope == scope)
        .map(|plan| {
            (
                plan.expression,
                crate::ssa::refine::RefineCallable {
                    callable: plan.callable,
                    thunk: plan.thunk,
                    captures: plan
                        .captures
                        .iter()
                        .map(|capture| crate::ssa::refine::RefineCapture {
                            symbol: capture.symbol,
                            unit_ty: capture.unit_ty,
                            ty: capture.concrete_view_source.unwrap_or(capture.ty),
                            captured_view: capture.concrete_view_source.map(|_| capture.ty),
                            checked_callable_layout: capture.callable_view.is_some()
                                || capture.concrete_view_source.is_some(),
                            mode: capture.mode,
                            borrow_kind: capture.borrow_kind,
                            effect: capture.effect,
                        })
                        .collect(),
                },
            )
        })
        .collect()
}
