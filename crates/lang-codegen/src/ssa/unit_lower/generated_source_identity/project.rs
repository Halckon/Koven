//! Adapt actual successful Unit lowering plans and existing generated source
//! proof to the optional native object receipt. No route or planner decision.
use super::{
    super::{FunctionPlan, planned_body::PlannedBodyContext},
    authenticate,
};
use crate::{
    project_route_observation as observation,
    project_route_observation::{ProjectRoute, ProjectSourceRole, SourceEvidence},
    ssa::{
        model::{Function, FunctionId},
        refine::RefineInputs,
        unit_plan::UnitFunctionInstanceKey,
    },
};
use lang_frontend::type_checking::UnitItemId;

fn instance_fields(
    key: &UnitFunctionInstanceKey,
) -> (
    Vec<(usize, usize)>,
    Vec<lang_frontend::type_checking::UnitTypeId>,
) {
    (
        key.callable_arguments()
            .iter()
            .map(|&(slot, token)| (slot, token.observation_index()))
            .collect(),
        key.type_arguments().to_vec(),
    )
}

pub(in crate::ssa::unit_lower) fn planned(context: &PlannedBodyContext<'_>, plan: &FunctionPlan) {
    if !observation::active() {
        return;
    }
    let instance = &plan.instance;
    let key = instance.key();
    if context.function_ids.get(key) != Some(&plan.id)
        || context.source_plan.source(instance.source_token()) != Some(key)
    {
        return;
    }
    let Some(parsed) = context.parsed_by_source.get(instance.source_unit().index()) else {
        return;
    };
    let Ok((item, _, span)) = super::super::unwrap_modified(parsed, instance.item()) else {
        return;
    };
    if item != plan.function_item
        || span.source_id() != instance.span().source_id()
        || parsed.source_id() != instance.span().source_id()
    {
        return;
    }
    let (callable_arguments, type_arguments) = instance_fields(key);
    observation::planned(
        plan.id,
        SourceEvidence {
            source_unit: instance.source_unit(),
            source_item: UnitItemId::new(instance.source_unit(), plan.function_item),
            owner_root: UnitItemId::new(instance.source_unit(), instance.item()),
            owner_span: span,
            source_token: instance.source_token().observation_index(),
            callable: key.target(),
            type_arguments,
            static_self: key.static_self(),
            callable_arguments,
            lowering_span: instance.span(),
            lambda: None,
            role: if key.deinit_owner().is_some() {
                ProjectSourceRole::Deinit
            } else {
                ProjectSourceRole::Ordinary
            },
        },
    );
}

pub(in crate::ssa::unit_lower) fn refined(function: &Function, role: Option<ProjectSourceRole>) {
    observation::completed(function, ProjectRoute::Refine, role);
}

pub(in crate::ssa::unit_lower) fn legacy(function: &Function, compatibility: bool) {
    observation::completed(
        function,
        if compatibility {
            ProjectRoute::Compatibility
        } else {
            ProjectRoute::LegacyNoRefineEntry
        },
        None,
    );
}

pub(in crate::ssa::unit_lower) fn generated(
    role: ProjectSourceRole,
    planned: FunctionId,
    function: &Function,
    inputs: &RefineInputs<'_>,
) {
    if !observation::active()
        || planned != function.id()
        || inputs.span.source_id() != inputs.parsed.source_id()
    {
        return;
    }
    // Same existing source-authentication contract as the test-only census.
    let Some(source) = authenticate(inputs) else {
        return;
    };
    let Some(key) = inputs.source_plan.source(inputs.source_token) else {
        return;
    };
    let (callable_arguments, type_arguments) = instance_fields(key);
    observation::planned(
        planned,
        SourceEvidence {
            source_unit: inputs.source_unit,
            source_item: UnitItemId::new(inputs.source_unit, source.owner_item),
            owner_root: UnitItemId::new(inputs.source_unit, source.owner_root),
            owner_span: source.owner_span,
            source_token: inputs.source_token.observation_index(),
            callable: source.owner,
            type_arguments,
            static_self: key.static_self(),
            callable_arguments,
            lowering_span: inputs.span,
            lambda: source.lambda,
            role,
        },
    );
    refined(function, Some(role));
}
