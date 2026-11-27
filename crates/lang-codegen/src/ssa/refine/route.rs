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
    SelectedList(SelectedListSite),
    Compatibility,
    #[cfg(test)]
    ForcedPerFamily,
}

/// Qualify the current callable before choosing a lowering path. The compatibility path
/// supports mixed bodies whose validated facts do not fit the complete refine subset.
pub(in crate::ssa) fn route(inputs: &RefineInputs<'_>) -> CallableRoute {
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
    if let Some(site) = build::first_borrowed_rebind::owned_nested_loop::checked_first_body(inputs)
    {
        #[cfg(test)]
        if PER_FAMILY_OVERRIDE.with(std::cell::Cell::get) {
            return CallableRoute::ForcedPerFamily;
        }
        return CallableRoute::SelectedList(site);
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
