//! Callable qualification and route selection.
use super::*;

/// Deterministic subset precheck; reads typed facts and AST construct kinds only.
pub(in crate::ssa) fn accepts(inputs: &RefineInputs<'_>) -> bool {
    subset::accepts(inputs)
        || build::first_borrowed_rebind::owned_nested_loop::accepts(inputs)
        || build::first_borrowed_rebind::prior_current::accepts(inputs)
}

pub(in crate::ssa) enum CallableRoute {
    Refine,
    OwnedNested(OwnedNestedSite),
    Compatibility,
    #[cfg(test)]
    ForcedPerFamily,
}

/// Qualify the current callable before choosing a lowering path. The compatibility path
/// supports mixed bodies whose validated facts do not fit the complete refine subset.
pub(in crate::ssa) fn route(inputs: &RefineInputs<'_>) -> CallableRoute {
    if let Some(item) = inputs.function_item {
        let function = lang_frontend::type_checking::UnitItemId::new(inputs.source_unit, item);
        if let Some(plan) = inputs.owned.selected_owned_function(function) {
            if plan
                .authenticated(inputs.typed, function, plan.provider())
                .is_some()
                && matches!(inputs.body, RefineBody::Block(scope)
                    if scope == plan.terminal_inputs().0.statement())
                && inputs.receiver.is_none()
                && inputs.substitutions.is_empty()
                && inputs.static_self.is_none()
                && matches!(
                    inputs.modes.as_slice(),
                    [
                        lang_frontend::type_checking::ParameterMode::Value,
                        lang_frontend::type_checking::ParameterMode::Value,
                        lang_frontend::type_checking::ParameterMode::Borrow
                    ]
                )
                && plan
                    .formations()
                    .into_iter()
                    .all(|leaf| inputs.callables.contains_key(&leaf))
            {
                return CallableRoute::Refine;
            }
            return CallableRoute::Compatibility;
        }
    }
    if let Some(pair) = inputs.mixed_owned_break {
        return if pair.matches(inputs) {
            CallableRoute::Refine
        } else {
            CallableRoute::Compatibility
        };
    }
    if let Some(pair) = inputs.mixed_owned_wrapper {
        return if pair.matches(inputs) {
            CallableRoute::Refine
        } else {
            CallableRoute::Compatibility
        };
    }
    if let Some(pair) = inputs.alternative_owned {
        return if pair.matches(inputs) {
            CallableRoute::Refine
        } else {
            CallableRoute::Compatibility
        };
    }
    if let Some(plan) = inputs.rotating {
        return if plan.matches(inputs) {
            CallableRoute::Refine
        } else {
            CallableRoute::Compatibility
        };
    }
    use build::first_borrowed_rebind::owned_nested_loop as carrier;
    if let Some(proof) = carrier::checked_first_body(inputs) {
        return admitted_owned_nested(|| OwnedNestedSite::SelectedList(Box::new(proof)));
    }
    if let Some(proof) = carrier::prior_thin_site(inputs) {
        return admitted_owned_nested(|| OwnedNestedSite::PriorThin(Box::new(proof)));
    }
    if !accepts(inputs) {
        return CallableRoute::Compatibility;
    }
    #[cfg(test)]
    if PER_FAMILY_OVERRIDE.with(std::cell::Cell::get) {
        return CallableRoute::ForcedPerFamily;
    }
    CallableRoute::Refine
}

// Indirect the admitted proof once, not on every route or for forced per-family tests.
fn admitted_owned_nested(site: impl FnOnce() -> OwnedNestedSite) -> CallableRoute {
    #[cfg(test)]
    if PER_FAMILY_OVERRIDE.with(std::cell::Cell::get) {
        return CallableRoute::ForcedPerFamily;
    }
    CallableRoute::OwnedNested(site())
}

#[cfg(test)]
thread_local! {
    static PER_FAMILY_OVERRIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Test-only: pin the per-family path to observe or fault-inject its private guards.
#[cfg(test)]
pub(crate) fn with_per_family_lowering<T>(lower: impl FnOnce() -> T) -> T {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            PER_FAMILY_OVERRIDE.with(|state| state.set(self.0));
        }
    }
    let previous = PER_FAMILY_OVERRIDE.with(|state| state.replace(true));
    let _reset = Reset(previous);
    lower()
}
