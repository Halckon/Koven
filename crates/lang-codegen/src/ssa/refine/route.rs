//! Callable qualification and route selection.
use super::*;

/// Deterministic subset precheck; reads typed facts and AST construct kinds only.
pub(in crate::ssa) fn accepts(inputs: &RefineInputs<'_>) -> bool {
    if inputs
        .partial_resource
        .is_some_and(|proof| proof.guarded.is_some())
    {
        return super::guarded_complementary::authenticates(inputs) && subset::accepts(inputs);
    }
    if inputs.nullable_lexical_resource.is_some() {
        return super::nullable_lexical::authenticates(inputs) && subset::accepts(inputs);
    }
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
    #[cfg(test)]
    subset::observe_abandoned_prefix_probe(inputs);
    // SPEC-1446 has its own sealed ordinary-body authority. A specialized
    // worker or fallback cannot substitute for the actual subset check.
    if inputs
        .partial_resource
        .is_some_and(|proof| proof.guarded.is_some())
    {
        if !super::guarded_complementary::authenticates(inputs) {
            #[cfg(test)]
            super::route_gate_trace::boundary(inputs.span, "guarded-complementary-rejected");
            return CallableRoute::Compatibility;
        }
        if !subset::accepts(inputs) {
            #[cfg(test)]
            super::route_gate_trace::boundary(inputs.span, "subset-and-fallback-rejected");
            return CallableRoute::Compatibility;
        }
        #[cfg(test)]
        if PER_FAMILY_OVERRIDE.with(std::cell::Cell::get) {
            return CallableRoute::ForcedPerFamily;
        }
        #[cfg(test)]
        super::route_gate_trace::boundary(inputs.span, "accepted");
        return CallableRoute::Refine;
    }
    // SPEC-1408 is a sealed ordinary-body route. Derived carrier/loop and
    // worker shortcuts cannot satisfy its source or ordinary subset proof.
    if inputs.nullable_lexical_resource.is_some() {
        if !super::nullable_lexical::authenticates(inputs) {
            #[cfg(test)]
            super::route_gate_trace::boundary(inputs.span, "nullable-lexical-rejected");
            return CallableRoute::Compatibility;
        }
        if !subset::accepts(inputs) {
            #[cfg(test)]
            super::route_gate_trace::boundary(inputs.span, "subset-and-fallback-rejected");
            return CallableRoute::Compatibility;
        }
        #[cfg(test)]
        if PER_FAMILY_OVERRIDE.with(std::cell::Cell::get) {
            // Prepared intake rejects ForcedPerFamily, as for other prepared
            // bodies; the test override cannot grant ordinary authorization.
            return CallableRoute::ForcedPerFamily;
        }
        #[cfg(test)]
        super::route_gate_trace::boundary(inputs.span, "accepted");
        return CallableRoute::Refine;
    }
    if let Some(item) = inputs.function_item {
        let function = lang_frontend::type_checking::UnitItemId::new(inputs.source_unit, item);
        if let Some(plan) = inputs.owned.selected_owned_function(function) {
            #[cfg(test)]
            super::route_gate_trace::boundary(inputs.span, "selected-owned");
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
        #[cfg(test)]
        super::route_gate_trace::boundary(inputs.span, "mixed-owned-break");
        return if pair.matches(inputs) {
            CallableRoute::Refine
        } else {
            CallableRoute::Compatibility
        };
    }
    if let Some(pair) = inputs.mixed_owned_wrapper {
        #[cfg(test)]
        super::route_gate_trace::boundary(inputs.span, "mixed-owned-wrapper");
        return if pair.matches(inputs) {
            CallableRoute::Refine
        } else {
            CallableRoute::Compatibility
        };
    }
    if let Some(pair) = inputs.alternative_owned {
        #[cfg(test)]
        super::route_gate_trace::boundary(inputs.span, "alternative-owned");
        return if pair.matches(inputs) {
            CallableRoute::Refine
        } else {
            CallableRoute::Compatibility
        };
    }
    if let Some(plan) = inputs.rotating {
        #[cfg(test)]
        super::route_gate_trace::boundary(inputs.span, "rotating");
        return if plan.matches(inputs) {
            CallableRoute::Refine
        } else {
            CallableRoute::Compatibility
        };
    }
    use build::first_borrowed_rebind::owned_nested_loop as carrier;
    if let Some(proof) = carrier::checked_first_body(inputs) {
        #[cfg(test)]
        super::route_gate_trace::boundary(inputs.span, "owned-nested-selected");
        return admitted_owned_nested(|| OwnedNestedSite::SelectedList(Box::new(proof)));
    }
    if let Some(proof) = carrier::prior_thin_site(inputs) {
        #[cfg(test)]
        super::route_gate_trace::boundary(inputs.span, "owned-nested-prior-thin");
        return admitted_owned_nested(|| OwnedNestedSite::PriorThin(Box::new(proof)));
    }
    if !accepts(inputs) {
        #[cfg(test)]
        super::route_gate_trace::boundary(inputs.span, "subset-and-fallback-rejected");
        return CallableRoute::Compatibility;
    }
    #[cfg(test)]
    if PER_FAMILY_OVERRIDE.with(std::cell::Cell::get) {
        return CallableRoute::ForcedPerFamily;
    }
    #[cfg(test)]
    super::route_gate_trace::boundary(inputs.span, "accepted");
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

#[cfg(all(test, feature = "project-route-observation-test-support"))]
pub(crate) fn per_family_override_active() -> bool {
    PER_FAMILY_OVERRIDE.with(std::cell::Cell::get)
}

/// Test-only: pin the per-family path to observe or fault-inject its private guards.
#[cfg(test)]
pub(crate) fn with_per_family_lowering<T>(lower: impl FnOnce() -> T) -> T {
    #[cfg(feature = "project-route-observation-test-support")]
    crate::project_route_observation::forced_path();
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
