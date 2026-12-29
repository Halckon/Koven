//! SPEC-0199 compilation-unit 可达 callable 与具体实例的确定性计划。
use lang_frontend::ownership_checking::UnitLoweringFacts;

mod borrow_view_capture;
mod call_routes;
pub(in crate::ssa) use borrow_view_capture::is_borrow_view_capture;
mod call_scope_index;
mod callable_instances;
mod concrete_types;
#[cfg(test)]
pub(in crate::ssa) mod direct_owned_field;
pub(in crate::ssa) mod generic_owned_identity;
pub(super) mod indexed_borrow_route;
mod interpolation;
use concrete_types::deinit;
mod recipe_validation;
mod runtime_layout;
pub(crate) mod scoped_owned;
mod static_calls;
mod stored_callables;

use std::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
use std::ops::Deref;

use lang_frontend::{
    ast::ItemId,
    name_resolution::{DeclarationId, SourceUnitId, UnitSymbolId, ValidatedCompilationUnitNames},
    parser::{Item, NameMarker, ParsedFile},
    source::Span,
    type_checking::{
        CompilationUnitTypes, NominalKind, UnitCallTarget, UnitCallableSignature,
        UnitCallableTarget, UnitExpressionId, UnitNominalSignature, UnitTypeId, UnitTypeKind,
    },
};
#[cfg(test)]
use lang_frontend::{
    name_resolution::SourceUnitInput,
    ownership_checking::{ValidatedCompilationUnitOwnership, owned_compilation_unit_view},
    source::SourceMap,
    type_checking::{TypeEnvironment, ValidatedCompilationUnitTypes},
};

#[cfg(test)]
use super::lowering_support::parsed_by_source_unit;
use super::{
    LoweringError, LoweringErrorKind,
    lowering_support::callable_instances::{CallableToken, SourceIdentity, SourceToken},
    lowering_support::error as lowering_error,
    unit_lower::span_contains,
};
pub(crate) use call_routes::{callable_static_self_receiver, resolve_unit_call_instance};
#[cfg(test)]
pub(super) use call_routes::{
    resolve_delegated_dispatch_owner_argument, resolve_inherited_dispatch_owner_argument,
};
use call_scope_index::{index_calls, index_explicit_function_addresses};
use callable_instances::CallablePlanner;
pub(crate) use callable_instances::UnitCallablePlan;
pub(in crate::ssa) use callable_instances::ordinary_identity_candidate;
pub(in crate::ssa) use callable_instances::{
    BorrowedCallbackCustody, NonLastBorrowSuffix, ThinOwnedExit, ThinOwnedWorker,
    is_scalar_value_class,
};
use concrete_types::contains_type_parameter;
pub(crate) use concrete_types::{resolve_concrete_type, resolve_enum_runtime_payload_types};
use recipe_validation::recipe_root_facts_for_instance;
use runtime_layout::classify_runtime_type_demands;
use runtime_layout::recipe_preflight::{
    collect_frontier_unit_recipe_failures, pending_recipe_frontier, preflight_unit_call_recipes,
    stable_recipe_failure,
};
pub(crate) use runtime_layout::resolve_nominal_runtime_field_types;
pub(in crate::ssa) use static_calls::static_call_callees;

pub(super) use lang_frontend::type_checking::MAX_UNIT_GENERIC_INSTANCES;

/// 一个 unit-wide 具体函数实例的规范 identity。
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct UnitFunctionInstanceKey {
    target: UnitCallableTarget,
    type_arguments: Vec<UnitTypeId>,
    static_self: Option<UnitTypeId>,
    /// Hidden deinit uses its nominal declaration as identity, never a source callable.
    deinit: bool,
    callable_arguments: Vec<(usize, CallableToken)>,
}

/// 一个已解析的 Borrow-only delegation receiver 投影。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct UnitDelegatedCallRoute {
    outer_receiver: UnitTypeId,
    field: UnitSymbolId,
    delegate_receiver: UnitTypeId,
}

impl UnitDelegatedCallRoute {
    pub(crate) const fn outer_receiver(self) -> UnitTypeId {
        self.outer_receiver
    }

    pub(crate) const fn field(self) -> UnitSymbolId {
        self.field
    }

    pub(crate) const fn delegate_receiver(self) -> UnitTypeId {
        self.delegate_receiver
    }
}

/// planner 与 expression lowerer 共用的静态 call route。
pub(crate) struct ResolvedUnitCallInstance {
    key: UnitFunctionInstanceKey,
    delegation: Vec<UnitDelegatedCallRoute>,
    dependent_owner_types: BTreeSet<UnitTypeId>,
}

impl ResolvedUnitCallInstance {
    pub(crate) const fn key(&self) -> &UnitFunctionInstanceKey {
        &self.key
    }

    pub(crate) fn delegation(&self) -> &[UnitDelegatedCallRoute] {
        &self.delegation
    }
}

/// dependent inherited owner concrete type 在当前 unit plan 中的最强运行时需求。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum UnitRuntimeTypeDemand {
    InstanceKeyOnly,
    RuntimeLayoutRequired,
}

/// 可达 callable 实例与 dependent owner 的确定性 strongest-demand 计划。
#[derive(Debug)]
pub(crate) struct UnitInstancePlan {
    instances: Vec<UnitPlannedInstance>,
    runtime_type_demands: BTreeMap<UnitTypeId, UnitRuntimeTypeDemand>,
    callables: UnitCallablePlan,
    body_analysis_identity: lang_frontend::type_checking::UnitBodyAnalysisIdentity,
}

// Route equality is structural; same-producer authority is checked separately.
impl PartialEq for UnitInstancePlan {
    fn eq(&self, other: &Self) -> bool {
        self.instances == other.instances
            && self.runtime_type_demands == other.runtime_type_demands
            && self.callables == other.callables
    }
}
impl Eq for UnitInstancePlan {}

#[derive(Clone, Copy, Debug)]
struct UnitRecipeFailure {
    root: UnitSymbolId,
    error: LoweringError,
}

type UnitRecipeRootFacts = BTreeMap<UnitSymbolId, BTreeSet<DeclarationId>>;

impl UnitInstancePlan {
    #[cfg(any(
        feature = "two-source-unit",
        all(test, feature = "e2-two-source-test-support")
    ))]
    pub(crate) fn instances(&self) -> &[UnitPlannedInstance] {
        &self.instances
    }
    #[cfg(test)]
    pub(crate) fn runtime_type_demand(&self, ty: UnitTypeId) -> Option<UnitRuntimeTypeDemand> {
        self.runtime_type_demands.get(&ty).copied()
    }

    pub(crate) fn into_parts(
        self,
    ) -> (
        Vec<UnitPlannedInstance>,
        BTreeMap<UnitTypeId, UnitRuntimeTypeDemand>,
        UnitCallablePlan,
    ) {
        (self.instances, self.runtime_type_demands, self.callables)
    }

    #[cfg(test)]
    pub(super) fn callable_plan(&self) -> &UnitCallablePlan {
        &self.callables
    }
}

#[cfg(test)]
impl Deref for UnitInstancePlan {
    type Target = [UnitPlannedInstance];

    fn deref(&self) -> &Self::Target {
        &self.instances
    }
}

#[cfg(test)]
impl IntoIterator for UnitInstancePlan {
    type Item = UnitPlannedInstance;
    type IntoIter = std::vec::IntoIter<UnitPlannedInstance>;

    fn into_iter(self) -> Self::IntoIter {
        self.instances.into_iter()
    }
}

impl UnitFunctionInstanceKey {
    pub(crate) fn new(declaration: DeclarationId, type_arguments: Vec<UnitTypeId>) -> Self {
        Self::for_target(UnitCallableTarget::Declaration(declaration), type_arguments)
    }

    pub(crate) fn for_target(target: UnitCallableTarget, type_arguments: Vec<UnitTypeId>) -> Self {
        Self::for_specialized_target(target, type_arguments, None)
    }

    pub(crate) fn for_specialized_target(
        target: UnitCallableTarget,
        type_arguments: Vec<UnitTypeId>,
        static_self: Option<UnitTypeId>,
    ) -> Self {
        Self {
            target,
            type_arguments,
            static_self,
            deinit: false,
            callable_arguments: Vec::new(),
        }
    }

    fn for_deinit(owner: DeclarationId) -> Self {
        Self {
            target: UnitCallableTarget::Declaration(owner),
            type_arguments: Vec::new(),
            static_self: None,
            deinit: true,
            callable_arguments: Vec::new(),
        }
    }

    pub(crate) const fn deinit_owner(&self) -> Option<DeclarationId> {
        match (self.deinit, self.target) {
            (true, UnitCallableTarget::Declaration(owner)) => Some(owner),
            _ => None,
        }
    }

    pub(crate) fn for_entry(declaration: DeclarationId) -> Self {
        Self::new(declaration, Vec::new())
    }

    pub(crate) const fn target(&self) -> UnitCallableTarget {
        self.target
    }

    pub(crate) fn type_arguments(&self) -> &[UnitTypeId] {
        &self.type_arguments
    }

    pub(crate) const fn static_self(&self) -> Option<UnitTypeId> {
        self.static_self
    }

    pub(crate) fn is_specialized(&self) -> bool {
        !self.type_arguments.is_empty()
            || self.static_self.is_some()
            || !self.callable_arguments.is_empty()
    }

    pub(in crate::ssa) fn callable_arguments(&self) -> &[(usize, CallableToken)] {
        &self.callable_arguments
    }
}

impl SourceIdentity for UnitFunctionInstanceKey {
    fn callable_arguments(&self) -> &[(usize, CallableToken)] {
        self.callable_arguments()
    }
}

/// lower 单个 body 所需的 source-local locator 与类型替换。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UnitPlannedInstance {
    key: UnitFunctionInstanceKey,
    source_token: SourceToken,
    source_unit: SourceUnitId,
    item: ItemId,
    substitutions: BTreeMap<UnitSymbolId, UnitTypeId>,
    owner: Option<DeclarationId>,
    span: Span,
}

impl UnitPlannedInstance {
    pub(crate) const fn key(&self) -> &UnitFunctionInstanceKey {
        &self.key
    }

    pub(in crate::ssa) const fn source_token(&self) -> SourceToken {
        self.source_token
    }

    pub(crate) const fn source_unit(&self) -> SourceUnitId {
        self.source_unit
    }

    pub(crate) const fn item(&self) -> ItemId {
        self.item
    }

    pub(crate) const fn substitutions(&self) -> &BTreeMap<UnitSymbolId, UnitTypeId> {
        &self.substitutions
    }

    pub(crate) const fn owner(&self) -> Option<DeclarationId> {
        self.owner
    }

    pub(crate) const fn span(&self) -> Span {
        self.span
    }
}

#[derive(Clone, Debug)]
struct UnitFunctionTemplate {
    target: UnitCallableTarget,
    source_unit: SourceUnitId,
    item: ItemId,
    type_parameters: Vec<UnitSymbolId>,
    owner: Option<DeclarationId>,
    span: Span,
    deinit: bool,
}

/// 从显式 entry 建立仅含可达函数的 unit-wide 具体实例计划。
#[cfg(test)]
pub(crate) fn plan_unit_instances(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &ValidatedCompilationUnitTypes,
    owned: &ValidatedCompilationUnitOwnership,
    entry: DeclarationId,
) -> Result<UnitInstancePlan, LoweringError> {
    plan_unit_instances_with_limit(
        sources,
        inputs,
        names,
        environment,
        typed,
        owned,
        entry,
        MAX_UNIT_GENERIC_INSTANCES,
    )
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) fn plan_unit_instances_with_limit(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &ValidatedCompilationUnitTypes,
    owned: &ValidatedCompilationUnitOwnership,
    entry: DeclarationId,
    max_generic_instances: usize,
) -> Result<UnitInstancePlan, LoweringError> {
    let unit = owned_compilation_unit_view(sources, inputs, names, environment, typed, owned)?;
    let parsed_by_source = parsed_by_source_unit(unit.inputs(), unit.names())?;
    plan_unit_instances_from_facts(
        &parsed_by_source,
        unit.names(),
        unit.types(),
        unit.ownership(),
        entry,
        max_generic_instances,
    )
}

/// 仅供已通过入口身份校验的 lowering driver 复用；不发布新的 frontend capability。
pub(super) fn plan_unit_instances_from_facts(
    parsed_by_source: &[&ParsedFile],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    entry: DeclarationId,
    max_generic_instances: usize,
) -> Result<UnitInstancePlan, LoweringError> {
    plan_unit_root_set_from_facts(
        parsed_by_source,
        names,
        typed,
        owned,
        &[entry],
        max_generic_instances,
        false,
    )
}

// Experimental root-set assembly shares the existing worklist, never separate plans.
// Production uses only the singleton wrapper above and retains its admission rules.
pub(super) fn plan_unit_root_set_from_facts(
    parsed_by_source: &[&ParsedFile],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    entries: &[DeclarationId],
    max_generic_instances: usize,
    top_level_only: bool,
) -> Result<UnitInstancePlan, LoweringError> {
    plan_unit_root_set_inner(
        parsed_by_source,
        names,
        typed,
        owned,
        entries,
        max_generic_instances,
        top_level_only,
        None,
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn plan_process_display_from_facts(
    parsed_by_source: &[&ParsedFile],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    entry: DeclarationId,
    max_generic_instances: usize,
    display: &ResolvedUnitCallInstance,
) -> Result<UnitInstancePlan, LoweringError> {
    plan_unit_root_set_inner(
        parsed_by_source,
        names,
        typed,
        owned,
        &[entry],
        max_generic_instances,
        false,
        Some(display),
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn plan_unit_root_set_inner(
    parsed_by_source: &[&ParsedFile],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    entries: &[DeclarationId],
    max_generic_instances: usize,
    top_level_only: bool,
    process_display: Option<&ResolvedUnitCallInstance>,
    indexed_preparation: Option<&lang_frontend::ownership_checking::IndexedBorrowPreparation>,
    identity: Option<ordinary_identity_candidate::WorklistRequest>,
) -> Result<UnitInstancePlan, LoweringError> {
    let templates = collect_templates(names, typed, parsed_by_source)?;
    let template_by_target = templates
        .iter()
        .enumerate()
        .map(|(index, template)| (template.target, index))
        .collect::<BTreeMap<_, _>>();
    if template_by_target.len() != templates.len() {
        return Err(LoweringError {
            kind: LoweringErrorKind::InvalidModel,
            span: None,
        });
    }
    let roots = entries.iter().copied().collect::<BTreeSet<_>>();
    if roots.is_empty() || roots.len() != entries.len() {
        return Err(LoweringError {
            kind: LoweringErrorKind::InvalidModel,
            span: None,
        });
    }
    for entry in &roots {
        let entry_template = template_by_target
            .get(&UnitCallableTarget::Declaration(*entry))
            .copied()
            .ok_or(LoweringError {
                kind: LoweringErrorKind::MissingFact,
                span: names
                    .names()
                    .index()
                    .declarations()
                    .get(entry.index())
                    .map(|declaration| declaration.name_span()),
            })?;
        let template = &templates[entry_template];
        if template.deinit
            || !template.type_parameters.is_empty()
            || (top_level_only && template.owner.is_some())
        {
            return Err(lowering_error(
                LoweringErrorKind::UnsupportedNode,
                template.span,
            ));
        }
    }

    let calls_by_template = index_calls(
        typed,
        owned,
        parsed_by_source,
        &templates,
        indexed_preparation,
    )?;
    let function_addresses =
        index_explicit_function_addresses(owned, parsed_by_source, &templates)?;
    let display_reads = interpolation::index_display_reads(owned, parsed_by_source, &templates)?;
    let mut pending = roots
        .iter()
        .copied()
        .map(UnitFunctionInstanceKey::for_entry)
        .collect::<BTreeSet<_>>();
    let mut planned = BTreeMap::new();
    let mut runtime_type_demands = BTreeMap::new();
    if let Some(display) = process_display {
        pending.insert(display.key.clone());
        for &ty in &display.dependent_owner_types {
            runtime_type_demands.insert(ty, UnitRuntimeTypeDemand::InstanceKeyOnly);
        }
    }
    let mut generic_instance_count = 0;
    let mut callables = CallablePlanner::new(
        names,
        parsed_by_source,
        typed,
        owned,
        &templates,
        &template_by_target,
    );
    callables.install_identity_request(identity);

    while let Some(key) = pending.pop_first() {
        if planned.contains_key(&key) {
            continue;
        }
        let template_index =
            template_by_target
                .get(&key.target())
                .copied()
                .ok_or(LoweringError {
                    kind: LoweringErrorKind::MissingFact,
                    span: None,
                })?;
        let template = &templates[template_index];
        if template.type_parameters.len() != key.type_arguments().len() {
            return Err(lowering_error(
                LoweringErrorKind::MissingFact,
                template.span,
            ));
        }
        if key.deinit != template.deinit {
            return Err(lowering_error(
                LoweringErrorKind::MissingFact,
                template.span,
            ));
        }
        let requires_static_self =
            !key.deinit && callable_static_self_receiver(typed, key.target())?;
        if requires_static_self != key.static_self().is_some() {
            return Err(lowering_error(
                LoweringErrorKind::MissingFact,
                template.span,
            ));
        }
        if key.is_specialized() && generic_instance_count >= max_generic_instances {
            let recipe_frontier = pending_recipe_frontier(&key, &pending, &planned);
            let mut recipe_failures = collect_frontier_unit_recipe_failures(
                typed,
                owned,
                &templates,
                &template_by_target,
                &calls_by_template,
                &recipe_frontier,
            )?;
            if !recipe_failures.is_empty() {
                return Err(stable_recipe_failure(&mut recipe_failures));
            }
            return Err(lowering_error(
                LoweringErrorKind::InstanceLimitExceeded,
                template.span,
            ));
        }
        let substitutions = template
            .type_parameters
            .iter()
            .copied()
            .zip(key.type_arguments().iter().copied())
            .collect::<BTreeMap<_, _>>();
        let source_token = callables.reserve_source(&key, template.span)?;
        let scoped_worker = callables.has_scoped_worker(&key);
        if !scoped_worker {
            callables.validate_arguments(&key, &substitutions, template.span)?;
        }
        callables.freeze_pointer_return(source_token, &mut pending, template.span)?;
        for &(target, span) in &function_addresses[template_index] {
            callables.freeze_function_address(target, &mut pending, span)?;
        }
        let instance_recipe_facts =
            recipe_root_facts_for_instance(typed, &template.type_parameters, key.type_arguments())?;

        let mut resource_lambdas = stored_callables::result_lambdas(
            typed,
            owned,
            names,
            parsed_by_source[template.source_unit.index()],
            template,
        );
        for (call_index, span) in &calls_by_template[template_index] {
            let call = &typed.calls()[*call_index];
            // SPEC-0918：受信 `thread` 不实例化函数体。调用点直接执行的闭包
            // 没有普通 callable 路由，只有已交付的跨线程实参可据此规划析构。
            if let Some(index) = super::thread_spawn::thread_spawn_argument(call) {
                if owned.call_may_dispatch(call.expression()) == Some(true) {
                    let lambda = owned
                        .call_argument_contracts_for(call.expression())
                        .nth(index)
                        .filter(|contract| contract.crosses_thread())
                        .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, *span))?
                        .argument();
                    if lambda.source_unit() == template.source_unit
                        && owned.call_argument_completed(lambda)
                        && owned.lambda_was_entered(lambda)
                        && owned.closure(lambda).is_some()
                    {
                        resource_lambdas.insert(lambda);
                    }
                }
                continue;
            }
            let target = match call.target() {
                UnitCallTarget::Declaration(declaration) => {
                    UnitCallableTarget::Declaration(declaration)
                }
                UnitCallTarget::Symbol(symbol) => UnitCallableTarget::Symbol(symbol),
                UnitCallTarget::External(_) => continue,
                UnitCallTarget::FunctionValue => {
                    if let Some(lambda) = deinit::directly_invoked_lambda(
                        owned,
                        parsed_by_source[template.source_unit.index()],
                        call,
                    )? {
                        resource_lambdas.insert(lambda);
                    }
                    continue;
                }
            };
            let mut call_recipe_failures = Vec::new();
            preflight_unit_call_recipes(
                typed,
                owned,
                *call_index,
                *span,
                (
                    key.static_self(),
                    Some(&substitutions),
                    &instance_recipe_facts,
                ),
                &mut call_recipe_failures,
            )?;
            if !call_recipe_failures.is_empty() {
                let recipe_frontier = pending_recipe_frontier(&key, &pending, &planned);
                let mut recipe_failures = collect_frontier_unit_recipe_failures(
                    typed,
                    owned,
                    &templates,
                    &template_by_target,
                    &calls_by_template,
                    &recipe_frontier,
                )?;
                recipe_failures.extend(call_recipe_failures);
                return Err(stable_recipe_failure(&mut recipe_failures));
            }
            let arguments = call
                .instance()
                .type_arguments()
                .iter()
                .map(|ty| {
                    resolve_concrete_type(typed, *ty, &substitutions, key.static_self(), *span)
                })
                .collect::<Result<Vec<_>, _>>()?;
            let receiver = call
                .receiver()
                .map(|receiver| {
                    resolve_concrete_type(
                        typed,
                        receiver.ty(),
                        &substitutions,
                        key.static_self(),
                        *span,
                    )
                })
                .transpose()?;
            if super::lowering_support::builtin_display_call(typed, call, receiver).is_some() {
                continue;
            }
            let mut target_key = call_routes::resolve_unit_call_instance_with_recipe_failures(
                typed,
                owned,
                target,
                arguments,
                receiver,
                call_routes::ReceiverDispatch::at_call(typed, call),
                *span,
                &UnitRecipeRootFacts::new(),
                &mut Vec::new(),
            )?;
            let target_template_index = template_by_target
                .get(&target_key.key().target())
                .copied()
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, *span))?;
            if target_key.key().type_arguments().len()
                != templates[target_template_index].type_parameters.len()
            {
                return Err(lowering_error(LoweringErrorKind::MissingFact, *span));
            }
            let scoped_dispatch = callables.scoped_owning_call(
                source_token,
                &substitutions,
                call,
                &target_key,
                &mut pending,
                &roots,
                *span,
            )?;
            let dispatches = if let Some(dispatches) = scoped_dispatch {
                dispatches
            } else {
                callables.specialize_call(
                    source_token,
                    &substitutions,
                    call,
                    &mut target_key,
                    &mut pending,
                    *span,
                )?
            };
            for dependent in target_key.dependent_owner_types {
                runtime_type_demands
                    .entry(dependent)
                    .or_insert(UnitRuntimeTypeDemand::InstanceKeyOnly);
            }
            if dispatches {
                pending.insert(target_key.key);
            }
        }

        callables.freeze_display_calls(
            source_token,
            &display_reads[template_index],
            &substitutions,
            key.static_self(),
            &mut pending,
            &mut runtime_type_demands,
        )?;
        callables.freeze_when_memberships(
            source_token,
            (template.source_unit, template.span),
            &substitutions,
            key.static_self(),
            &mut pending,
            &mut runtime_type_demands,
        )?;
        callables.freeze_runtime_callbacks(
            source_token,
            &substitutions,
            &mut pending,
            template.span,
        )?;
        resource_lambdas.extend(callables.selected_resource_lambdas(source_token));
        deinit::plan_instance_deinits(
            typed,
            owned,
            names,
            parsed_by_source[template.source_unit.index()],
            template,
            &key,
            &substitutions,
            &resource_lambdas,
            &mut pending,
        )?;

        if key.is_specialized() {
            generic_instance_count += 1;
        }
        planned.insert(
            key.clone(),
            UnitPlannedInstance {
                key,
                source_token,
                source_unit: template.source_unit,
                item: template.item,
                substitutions,
                owner: template.owner,
                span: template.span,
            },
        );
    }

    let instances = planned.into_values().collect::<Vec<_>>();
    classify_runtime_type_demands(
        typed,
        parsed_by_source,
        &instances,
        &mut runtime_type_demands,
    )?;
    let callables = callables.finish(&instances)?;
    Ok(UnitInstancePlan {
        instances,
        runtime_type_demands,
        callables,
        body_analysis_identity: lang_frontend::type_checking::UnitBodyAnalysisIdentity::new(typed),
    })
}

fn collect_templates(
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    parsed_by_source: &[&ParsedFile],
) -> Result<Vec<UnitFunctionTemplate>, LoweringError> {
    let signatures = typed.signatures();
    let mut templates = Vec::new();
    let mut companion_templates = Vec::new();
    for declaration in names.names().index().declarations() {
        let signature = signatures.declaration(declaration.id()).ok_or_else(|| {
            lowering_error(LoweringErrorKind::MissingFact, declaration.name_span())
        })?;
        if let Some(callable) = signature.callable() {
            if callable.target() != UnitCallableTarget::Declaration(declaration.id()) {
                return Err(lowering_error(
                    LoweringErrorKind::MissingFact,
                    declaration.name_span(),
                ));
            }
            let parsed = parsed_by_source
                .get(declaration.source_unit().index())
                .copied()
                .ok_or(LoweringError {
                    kind: LoweringErrorKind::MissingFact,
                    span: None,
                })?;
            let span = parsed
                .ast()
                .items()
                .get(declaration.root())
                .map_err(|_| LoweringError {
                    kind: LoweringErrorKind::MissingFact,
                    span: Some(declaration.name_span()),
                })?
                .span();
            templates.push(UnitFunctionTemplate {
                target: UnitCallableTarget::Declaration(declaration.id()),
                source_unit: declaration.source_unit(),
                item: declaration.root(),
                type_parameters: callable.type_parameters().to_vec(),
                owner: None,
                span,
                deinit: false,
            });
        }
        let Some(nominal) = signature.nominal() else {
            continue;
        };
        let parsed = parsed_by_source
            .get(declaration.source_unit().index())
            .copied()
            .ok_or(LoweringError {
                kind: LoweringErrorKind::MissingFact,
                span: None,
            })?;
        if let Some(template) = deinit::template(nominal, parsed)? {
            templates.push(template);
        }
        // Keep nominal ownership for naming, while companion signatures only
        // bind the type parameters explicitly declared by the callable.
        for (members, owner_parameters, destination) in [
            (nominal.members(), nominal.type_parameters(), &mut templates),
            (
                nominal.companion_members(),
                &[][..],
                &mut companion_templates,
            ),
        ] {
            for member in members {
                let UnitCallableTarget::Symbol(symbol) = member.target() else {
                    return Err(lowering_error(
                        LoweringErrorKind::MissingFact,
                        member.name_span(),
                    ));
                };
                let item = callable_item(parsed, member)?;
                let span = parsed
                    .ast()
                    .items()
                    .get(item)
                    .map_err(|_| {
                        lowering_error(LoweringErrorKind::MissingFact, member.name_span())
                    })?
                    .span();
                let mut type_parameters = owner_parameters.to_vec();
                type_parameters.extend_from_slice(member.type_parameters());
                destination.push(UnitFunctionTemplate {
                    target: UnitCallableTarget::Symbol(symbol),
                    source_unit: symbol.source_unit(),
                    item,
                    type_parameters,
                    owner: Some(declaration.id()),
                    span,
                    deinit: false,
                });
            }
        }
    }
    templates.extend(companion_templates);
    Ok(templates)
}

fn callable_item(
    parsed: &ParsedFile,
    callable: &UnitCallableSignature,
) -> Result<ItemId, LoweringError> {
    parsed
        .ast()
        .items()
        .iter()
        .find_map(|(item, node)| match node.payload() {
            Item::Function {
                name: NameMarker::Present(span),
                ..
            } if *span == callable.name_span() => Some(item),
            _ => None,
        })
        .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, callable.name_span()))
}

pub(crate) fn unit_callable_signature(
    typed: &CompilationUnitTypes,
    target: UnitCallableTarget,
) -> Option<&UnitCallableSignature> {
    match target {
        UnitCallableTarget::Declaration(declaration) => typed
            .signatures()
            .declaration(declaration)
            .and_then(|signature| signature.callable()),
        UnitCallableTarget::Symbol(_) => typed
            .signatures()
            .declarations()
            .iter()
            .filter_map(|signature| signature.nominal())
            .flat_map(|nominal| nominal.members().iter().chain(nominal.companion_members()))
            .find(|callable| callable.target() == target),
    }
}

fn unit_callable_owner(
    typed: &CompilationUnitTypes,
    target: UnitCallableTarget,
) -> Option<(DeclarationId, usize)> {
    match target {
        UnitCallableTarget::Declaration(_) => None,
        UnitCallableTarget::Symbol(_) => typed
            .signatures()
            .declarations()
            .iter()
            .filter_map(|signature| signature.nominal())
            .find(|nominal| {
                nominal
                    .members()
                    .iter()
                    .chain(nominal.companion_members())
                    .any(|callable| callable.target() == target)
            })
            .map(|nominal| (nominal.declaration(), nominal.type_parameters().len())),
    }
}

#[cfg(test)]
mod root_set_tests;
