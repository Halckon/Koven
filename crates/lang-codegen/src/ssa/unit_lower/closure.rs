//! compilation-unit lambda 的 function pointer/concrete closure、thunk 与调用 lowering。
pub(in crate::ssa) mod previous_choice_preflight;

use lang_frontend::ownership_checking::UnitLoweringFacts;
pub(in crate::ssa) mod alternative_owned;
mod capture_layout;
mod declaration;
pub(super) use declaration::refine_thunk;
pub(super) mod guarded_layout;
mod nested;

use std::collections::BTreeMap;

use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{
        Namespace, SourceUnitId, SymbolKind, UnitSymbolId, ValidatedCompilationUnitNames,
    },
    ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource},
    parser::Expression,
    source::Span,
    type_checking::{
        BuiltinType, Copyability, ParameterMode, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

use super::{
    FunctionPlan, LoweredValue, UnitExpressionLowerer, builtin_type, lowering_error, require_value,
    resolve_concrete_type, span_contains, span_key, strictly_contains,
    type_lower::UnitTypeLowering,
};
use crate::ssa::{
    LoweringError, LoweringErrorKind,
    model::{
        ClosureCaptureMode as SsaCaptureMode, ClosureCaptureType, EntityType, FunctionId, LoanKind,
        Module, Operation, Origin, SsaTypeId,
    },
};

pub(super) type CallableLayouts = BTreeMap<
    (
        crate::ssa::lowering_support::callable_instances::SourceToken,
        UnitExpressionId,
    ),
    CallableLayout,
>;

pub(in crate::ssa) type CallablePlanKey = (FunctionId, UnitExpressionId);

#[derive(Clone, Copy)]
pub(in crate::ssa) struct CapturePlan {
    symbol: UnitSymbolId,
    unit_ty: UnitTypeId,
    ty: SsaTypeId,
    storage: SsaTypeId,
    callable_view: Option<SsaTypeId>,
    concrete_view_source: Option<SsaTypeId>,
    mode: ClosureCaptureMode,
    effect: ClosureCaptureEffect,
    span: Span,
}

pub(in crate::ssa) struct CallableLayout {
    enclosing: Option<UnitExpressionId>,
    identity: String,
    parameters: Vec<EntityType>,
    returns: Vec<SsaTypeId>,
    source_unit: SourceUnitId,
    pub(super) callable: SsaTypeId,
    environment: Option<SsaTypeId>,
    body: StatementId,
    span: Span,
    parameter_symbols: Vec<UnitSymbolId>,
    parameter_modes: Vec<ParameterMode>,
    return_type: UnitTypeId,
    result_expression: Option<ExpressionId>,
    captures: Vec<CapturePlan>,
    substitutions: BTreeMap<UnitSymbolId, UnitTypeId>,
    static_self: Option<UnitTypeId>,
}

#[derive(Clone)]
pub(in crate::ssa) struct CallablePlan {
    pub(in crate::ssa) scope: FunctionId,
    enclosing: Option<UnitExpressionId>,
    pub(in crate::ssa) source_token: crate::ssa::lowering_support::callable_instances::SourceToken,
    pub(in crate::ssa) source_unit: SourceUnitId,
    pub(in crate::ssa) expression: UnitExpressionId,
    pub(in crate::ssa) callable: SsaTypeId,
    pub(in crate::ssa) environment: Option<SsaTypeId>,
    pub(in crate::ssa) thunk: FunctionId,
    pub(in crate::ssa) body: StatementId,
    pub(in crate::ssa) span: Span,
    pub(in crate::ssa) parameter_symbols: Vec<UnitSymbolId>,
    pub(in crate::ssa) parameter_modes: Vec<ParameterMode>,
    pub(in crate::ssa) return_type: UnitTypeId,
    pub(in crate::ssa) result_expression: Option<ExpressionId>,
    pub(in crate::ssa) captures: Vec<CapturePlan>,
    pub(in crate::ssa) substitutions: BTreeMap<UnitSymbolId, UnitTypeId>,
    pub(in crate::ssa) static_self: Option<UnitTypeId>,
}

/// The lambdas lowered inside `scope`, as the refinement layer sees them (ADR-0034).
pub(super) fn refine_callables(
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
                            ty: capture.concrete_view_source.unwrap_or(capture.ty),
                            captured_view: capture.concrete_view_source.map(|_| capture.ty),
                            checked_callable_layout: capture.callable_view.is_some()
                                || capture.concrete_view_source.is_some(),
                            mode: capture.mode,
                            effect: capture.effect,
                        })
                        .collect(),
                },
            )
        })
        .collect()
}

pub(in crate::ssa) fn declare(
    module: &mut Module,
    plans: &[FunctionPlan],
    layouts: CallableLayouts,
) -> Result<BTreeMap<CallablePlanKey, CallablePlan>, LoweringError> {
    let owners = plans
        .iter()
        .map(|plan| (plan.instance.source_token(), plan.id))
        .collect::<BTreeMap<_, _>>();
    let mut staged = BTreeMap::new();
    for ((source, expression), layout) in layouts {
        let scope = *owners
            .get(&source)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, layout.span))?;
        let thunk = declaration::thunk(
            module,
            &layout.identity,
            layout.callable,
            layout.returns,
            layout.parameters,
            layout.span,
        )?;
        staged.insert(
            (source, expression),
            (
                layout.enclosing,
                CallablePlan {
                    scope,
                    enclosing: layout.enclosing,
                    source_token: source,
                    source_unit: layout.source_unit,
                    expression,
                    callable: layout.callable,
                    environment: layout.environment,
                    thunk,
                    body: layout.body,
                    span: layout.span,
                    parameter_symbols: layout.parameter_symbols,
                    parameter_modes: layout.parameter_modes,
                    return_type: layout.return_type,
                    result_expression: layout.result_expression,
                    captures: layout.captures,
                    substitutions: layout.substitutions,
                    static_self: layout.static_self,
                },
            ),
        );
    }
    nested::bind_enclosing_thunks(staged)
}

impl UnitExpressionLowerer<'_> {
    pub(super) fn lower_callable_literal(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<LoweredValue, LoweringError> {
        let plan = self
            .callable_plans
            .get(&(
                self.function.id,
                UnitExpressionId::new(self.source_unit, expression),
            ))
            .cloned()
            .ok_or_else(|| lowering_error(LoweringErrorKind::UnsupportedNode, span))?;
        // Captured closures are lowered by `ssa::refine` (SPEC-0370 / SPEC-0393).
        if let Some(capture) = plan.captures.first() {
            let err_span = if self.closure_binding_context {
                capture.span
            } else {
                span
            };
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, err_span));
        }
        let (_, results) = self
            .function
            .append_instruction(
                self.block,
                Operation::FunctionAddress { target: plan.thunk },
                vec![EntityType::Value(plan.callable)],
                Origin::Source(span),
            )
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
        Ok(LoweredValue::Value(require_value(results[0], span)?))
    }

    pub(super) fn closure_origin(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<UnitExpressionId>, LoweringError> {
        let node = self
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .map_err(|_| LoweringError {
                kind: LoweringErrorKind::MissingFact,
                span: None,
            })?;
        match node.payload() {
            Expression::Lambda { .. } => {
                Ok(Some(UnitExpressionId::new(self.source_unit, expression)))
            }
            Expression::Group { expression } => self.closure_origin(*expression),
            _ => Ok(None),
        }
    }
}

pub(in crate::ssa) mod layout {
    //! Callable layouts precede source signatures; thunk declarations follow them.

    use super::*;
    use lang_frontend::{
        ownership_checking::UnitCallableOrigin,
        parser::{Statement, VariableKind},
    };

    mod mutable_pointer_facts;
    use mutable_pointer_facts::MutablePointerLayoutFacts;

    // A function signature does not determine whether the value needs an
    // environment. Require this exact local binding's checked pointer producer.
    fn owned_pointer_capture_layout(
        parsed: &lang_frontend::parser::ParsedFile,
        facts: (
            &ValidatedCompilationUnitNames,
            &lang_frontend::type_checking::CompilationUnitTypes,
            &dyn UnitLoweringFacts,
        ),
        source: &BTreeMap<usize, (Span, Span, VariableKind, ExpressionId)>,
        symbol: UnitSymbolId,
        concrete: UnitTypeId,
        (scope, capture): (Span, Span),
        mutable: impl FnOnce(Span) -> Option<UnitExpressionId>,
    ) -> Option<()> {
        let (names, typed, owned) = facts;
        let unit = names
            .names()
            .source_units()
            .get(symbol.source_unit().index())?;
        let declaration = unit.resolution().symbols().get(symbol.symbol().index())?;
        if declaration.kind() != SymbolKind::Variable {
            return None;
        }
        let UnitTypeKind::Function {
            parameters,
            return_type,
            ..
        } = typed.types().get(concrete)?
        else {
            return None;
        };
        if !parameters.is_empty() || builtin_type(typed, *return_type) != Some(BuiltinType::Unit) {
            return None;
        }
        let &(name, binding, kind, initializer) = source.get(&declaration.span().start())?;
        if name != declaration.span()
            || !span_contains(scope, binding)
            || binding.end() > capture.start()
        {
            return None;
        }
        let checked_pointer = |expression| {
            let id = UnitExpressionId::new(symbol.source_unit(), expression);
            let node = parsed.ast().expressions().get(expression).ok()?;
            (matches!(node.payload(), Expression::Lambda { .. })
                && typed.expression_type(id) == Some(concrete)
                && owned.callable_origin(id)?.origin() == UnitCallableOrigin::Lambda(id)
                && owned.closure(id)?.move_owned()
                && owned.captures_of(id).next().is_none())
            .then_some(())
        };
        checked_pointer(initializer)?;
        match kind {
            VariableKind::Val => Some(()),
            VariableKind::Var => {
                let write = typed.assignment(mutable(binding)?)?;
                if write.operator() != lang_frontend::parser::AssignmentOperator::Assign
                    || !write.falls_through()
                    || write.target_type() != concrete
                    || write.value().source_unit() != symbol.source_unit()
                {
                    return None;
                }
                // This proves layout, not a substitution of the initializer.
                checked_pointer(write.value().expression())
            }
            _ => None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::ssa) fn declare(
        module: &mut Module,
        parsed_by_source: &[&lang_frontend::parser::ParsedFile],
        instances: &[crate::ssa::unit_plan::UnitPlannedInstance],
        names: &ValidatedCompilationUnitNames,
        typed: &lang_frontend::type_checking::CompilationUnitTypes,
        owned: &dyn UnitLoweringFacts,
        types: &mut UnitTypeLowering,
        guarded: &mut guarded_layout::GuardedPlans,
        previous: &mut previous_choice_preflight::Choices,
        alternative: &mut alternative_owned::Choices,
    ) -> Result<CallableLayouts, LoweringError> {
        let mut closures = BTreeMap::new();
        let mut local_initializers = BTreeMap::new();
        let mut iteration_elements = None;
        let mut mutable_layout = None;
        for (ordinal, instance) in instances.iter().enumerate() {
            let references =
                super::super::symbol_references(names, instance.source_unit(), Namespace::Value);
            let parsed = parsed_by_source
                .get(instance.source_unit().index())
                .copied()
                .ok_or(LoweringError {
                    kind: LoweringErrorKind::MissingFact,
                    span: None,
                })?;
            let alternative_site = if alternative_owned::has_receipt(parsed, instance, owned) {
                let plan = alternative_owned::exact(parsed, instance, names, owned)
                    .filter(|plan| plan.matched(owned))
                    .ok_or_else(|| {
                        lowering_error(LoweringErrorKind::MissingFact, instance.span())
                    })?;
                Some(plan)
            } else {
                None
            };
            let lambdas = parsed
                .ast()
                .expressions()
                .iter()
                .filter_map(|(expression, node)| {
                    let id = UnitExpressionId::new(instance.source_unit(), expression);
                    (matches!(node.payload(), Expression::Lambda { .. })
                        // Static descriptors also include lambdas after a terminating prefix.
                        && owned.callable_origin(id).is_some_and(|fact| {
                            fact.origin()
                                == lang_frontend::ownership_checking::UnitCallableOrigin::Lambda(id)
                        }))
                    .then_some((expression, node.span()))
                })
                .filter(|(_, span)| span_contains(instance.span(), *span))
                .collect::<Vec<_>>();
            for &(expression, span) in &lambdas {
                let id = UnitExpressionId::new(instance.source_unit(), expression);
                let mut parents = lambdas
                    .iter()
                    .filter(|(_, owner)| strictly_contains(*owner, span));
                let mut thin_parent = None;
                let enclosing = if let Some(&(lambda, parent_span)) = parents.next() {
                    let parent = UnitExpressionId::new(instance.source_unit(), lambda);
                    let list = nested::admit(owned, typed, id, parent);
                    if !list {
                        thin_parent = nested::thin_child(
                            owned,
                            typed,
                            parsed,
                            id,
                            parent,
                            (names, &references),
                        )
                        .map(|shape| (parent_span, shape));
                    }
                    if parents.next().is_some() || (thin_parent.is_none() && !list) {
                        return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
                    }
                    Some(parent)
                } else {
                    None
                };
                let node = parsed
                    .ast()
                    .expressions()
                    .get(expression)
                    .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?;
                let Expression::Lambda {
                    opener_span,
                    parameters,
                    arrow_span,
                    body,
                    ..
                } = node.payload()
                else {
                    return Err(lowering_error(LoweringErrorKind::MissingFact, span));
                };
                let descriptor = owned
                    .closure(id)
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
                let ty = typed
                    .expression_type(id)
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
                let UnitTypeKind::Function {
                    parameters: callable_parameters,
                    return_type,
                    ..
                } = typed
                    .types()
                    .get(ty)
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?
                else {
                    return Err(lowering_error(LoweringErrorKind::MissingFact, span));
                };
                let return_type = resolve_concrete_type(
                    typed,
                    *return_type,
                    instance.substitutions(),
                    instance.key().static_self(),
                    span,
                )?;
                let parameter_spans = if arrow_span.is_none()
                    && parameters.is_empty()
                    && callable_parameters.len() == 1
                {
                    std::slice::from_ref(opener_span)
                } else {
                    parameters.as_slice()
                };
                if parameter_spans.len() != callable_parameters.len() {
                    return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
                }
                let mut callable_parameter_types = Vec::with_capacity(callable_parameters.len());
                let mut parameter_symbols = Vec::with_capacity(callable_parameters.len());
                let mut parameter_modes = Vec::with_capacity(callable_parameters.len());
                let mut move_only_value_parameters = Vec::new();
                for (parameter, parameter_span) in callable_parameters.iter().zip(parameter_spans) {
                    let concrete = resolve_concrete_type(
                        typed,
                        parameter.ty(),
                        instance.substitutions(),
                        instance.key().static_self(),
                        *parameter_span,
                    )?;
                    let supported_value = parameter.mode() == ParameterMode::Value
                        && super::super::type_lower::is_supported_storage_type(typed, concrete);
                    let supported_storage_borrow = parameter.mode() == ParameterMode::Borrow
                        && super::super::type_lower::is_supported_storage_type(typed, concrete);
                    if parameter.mode() == ParameterMode::Inout
                        || (!supported_value
                            && !supported_storage_borrow
                            && typed.copyability(concrete) != Copyability::Copyable)
                        || (parameter.mode() == ParameterMode::Borrow
                            && builtin_type(typed, concrete) == Some(BuiltinType::Unit))
                    {
                        return Err(lowering_error(
                            LoweringErrorKind::UnsupportedNode,
                            *parameter_span,
                        ));
                    }
                    let symbol = names
                        .names()
                        .source_units()
                        .get(instance.source_unit().index())
                        .and_then(|source| {
                            source.resolution().symbols().iter().find(|symbol| {
                                symbol.span() == *parameter_span
                                    && symbol.kind() == SymbolKind::LambdaParameter
                            })
                        })
                        .and_then(|parameter_symbol| {
                            typed.body_symbol_types().keys().copied().find(|symbol| {
                                symbol.source_unit() == instance.source_unit()
                                    && symbol.symbol() == parameter_symbol.id()
                            })
                        })
                        .ok_or_else(|| {
                            lowering_error(LoweringErrorKind::MissingFact, *parameter_span)
                        })?;
                    if supported_value && typed.copyability(concrete) == Copyability::MoveOnly {
                        move_only_value_parameters.push(symbol);
                    }
                    parameter_symbols.push(symbol);
                    parameter_modes.push(parameter.mode());
                    let ty = types.intern(module, typed, concrete, *parameter_span)?;
                    callable_parameter_types.push(match parameter.mode() {
                        ParameterMode::Value => EntityType::Value(ty),
                        ParameterMode::Borrow => EntityType::Loan {
                            kind: LoanKind::Shared,
                            target: ty,
                        },
                        ParameterMode::Inout => unreachable!("Inout was rejected above"),
                    });
                }
                let result_builtin = builtin_type(typed, return_type);
                let never_returns = result_builtin == Some(BuiltinType::Nothing);
                let returns_value = !matches!(
                    result_builtin,
                    Some(BuiltinType::Unit | BuiltinType::Nothing)
                );
                let result_expression = returns_value
                    .then(|| declaration::lambda_tail_expression(parsed, *body, span))
                    .transpose()?;
                if returns_value && typed.copyability(return_type) == Copyability::MoveOnly {
                    let tail = result_expression
                        .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
                    let tail_node = parsed
                        .ast()
                        .expressions()
                        .get(tail)
                        .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?;
                    if !matches!(tail_node.payload(), Expression::Return { .. }) {
                        let tail_id = UnitExpressionId::new(instance.source_unit(), tail);
                        let tail_type = typed
                            .expression_type(tail_id)
                            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
                        let tail_type = resolve_concrete_type(
                            typed,
                            tail_type,
                            instance.substitutions(),
                            instance.key().static_self(),
                            span,
                        )?;
                        let category = typed.expression_category(tail_id);
                        let parameter_place = category
                            == Some(lang_frontend::type_checking::ExpressionCategory::Place)
                            && direct_reference_symbol(parsed, tail, &references)
                                .is_some_and(|symbol| move_only_value_parameters.contains(&symbol));
                        if (category
                            != Some(lang_frontend::type_checking::ExpressionCategory::Temporary)
                            && !parameter_place)
                            || tail_type != return_type
                        {
                            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
                        }
                    }
                    if !super::super::type_lower::is_supported_storage_type(typed, return_type) {
                        return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
                    }
                }
                let callable_returns = if returns_value {
                    vec![types.intern(module, typed, return_type, span)?]
                } else {
                    Vec::new()
                };
                let mut captures = Vec::new();
                let mut environment_fields = Vec::new();
                let mut capture_types = Vec::new();
                let capture_facts = owned.captures_of(id).collect::<Vec<_>>();

                if let Some(evidence) = owned.guarded_capture_layout(id) {
                    guarded_layout::declare(
                        module,
                        (&closures, instance.source_token()),
                        typed,
                        evidence,
                        id,
                        ordinal,
                        span,
                        &capture_facts,
                        crate::ssa::model::CallableSignature {
                            parameters: callable_parameter_types.clone(),
                            returns: callable_returns.clone(),
                            never_returns,
                        },
                        |callable, environment, thunk, capture| CallablePlan {
                            scope: thunk,
                            enclosing,
                            source_token: instance.source_token(),
                            source_unit: instance.source_unit(),
                            expression: id,
                            callable,
                            environment: Some(environment),
                            thunk,
                            body: *body,
                            span,
                            parameter_symbols: parameter_symbols.clone(),
                            parameter_modes: parameter_modes.clone(),
                            return_type,
                            result_expression,
                            captures: vec![capture],
                            substitutions: instance.substitutions().clone(),
                            static_self: instance.key().static_self(),
                        },
                        guarded,
                    )?;
                    continue;
                }
                if let Some(proof) = owned.previous_choice_wrapper(id) {
                    let plans = previous_choice_preflight::declare(
                        module,
                        &closures,
                        instance.source_token(),
                        proof,
                        span,
                        &capture_facts,
                        crate::ssa::model::CallableSignature {
                            parameters: callable_parameter_types.clone(),
                            returns: callable_returns.clone(),
                            never_returns,
                        },
                        |callable, environment, thunk, capture| CallablePlan {
                            scope: thunk,
                            enclosing,
                            source_token: instance.source_token(),
                            source_unit: instance.source_unit(),
                            expression: id,
                            callable,
                            environment: Some(environment),
                            thunk,
                            body: *body,
                            span,
                            parameter_symbols: parameter_symbols.clone(),
                            parameter_modes: parameter_modes.clone(),
                            return_type,
                            result_expression,
                            captures: vec![capture],
                            substitutions: instance.substitutions().clone(),
                            static_self: instance.key().static_self(),
                        },
                    )?;
                    if previous
                        .insert((instance.source_token(), proof.scope()), plans)
                        .is_some()
                    {
                        return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
                    }
                    continue;
                }
                if let Some(site) = &alternative_site
                    && alternative_owned::declare_enclosing(
                        module,
                        site,
                        owned,
                        id,
                        &closures,
                        span,
                        *body,
                        return_type,
                        alternative,
                    )?
                {
                    continue;
                }
                for capture in capture_facts {
                    if capture.borrow_kind()
                        == Some(lang_frontend::ownership_checking::LoanKind::Exclusive)
                    {
                        return Err(lowering_error(
                            LoweringErrorKind::UnsupportedNode,
                            capture.reference_span(),
                        ));
                    }
                    let UnitClosureCaptureSource::Symbol(symbol) = capture.source() else {
                        return Err(lowering_error(
                            LoweringErrorKind::UnsupportedNode,
                            capture.reference_span(),
                        ));
                    };
                    if (capture.mode() == ClosureCaptureMode::Owned
                        && (!descriptor.move_owned()
                            || !matches!(
                                capture.effect(),
                                ClosureCaptureEffect::Copy | ClosureCaptureEffect::Move
                            )))
                        || (capture.mode() == ClosureCaptureMode::Shared
                            && (descriptor.move_owned()
                                || capture.effect() != ClosureCaptureEffect::Borrow))
                    {
                        return Err(lowering_error(
                            LoweringErrorKind::UnsupportedNode,
                            capture.reference_span(),
                        ));
                    }
                    let concrete = resolve_concrete_type(
                        typed,
                        capture.ty(),
                        instance.substitutions(),
                        instance.key().static_self(),
                        capture.reference_span(),
                    )?;
                    if builtin_type(typed, concrete) == Some(BuiltinType::Unit) {
                        return Err(lowering_error(
                            LoweringErrorKind::UnsupportedNode,
                            capture.reference_span(),
                        ));
                    }
                    let capture_span = capture.reference_span();
                    let checked = if thin_parent.is_some()
                        || (capture.mode() == ClosureCaptureMode::Owned
                            && capture.effect() == ClosureCaptureEffect::Move
                            && capture_layout::unit_callable(typed, concrete))
                    {
                        let locals = local_initializers
                            .entry(instance.source_unit())
                            .or_insert_with(|| capture_layout::local_initializers(parsed));
                        let checked = thin_parent
                            .is_none()
                            .then(|| {
                                capture_layout::owned_literal(
                                    (&closures, instance.source_token()),
                                    (names, typed, owned),
                                    (
                                        locals,
                                        iteration_elements.get_or_insert_with(|| {
                                            capture_layout::named_iteration_elements(typed)
                                        }),
                                    ),
                                    symbol,
                                    concrete,
                                    (instance.span(), capture_span),
                                    || {
                                        let index = mutable_layout.get_or_insert_with(|| {
                                            MutablePointerLayoutFacts::index(
                                                names,
                                                typed,
                                                parsed_by_source,
                                            )
                                        });
                                        index.references.get(&symbol).is_some_and(|uses| {
                                            if alternative_site.as_ref().is_some_and(|site| {
                                                site.certified_exclusive_base_use(
                                                    id,
                                                    uses,
                                                    capture_span,
                                                )
                                            }) {
                                                return true;
                                            }
                                            uses.as_slice() == [capture_span]
                                        })
                                    },
                                )
                                .or_else(|| {
                                    owned_pointer_capture_layout(
                                        parsed,
                                        (names, typed, owned),
                                        locals,
                                        symbol,
                                        concrete,
                                        (instance.span(), capture_span),
                                        |binding| {
                                            let index = mutable_layout.get_or_insert_with(|| {
                                                MutablePointerLayoutFacts::index(
                                                    names,
                                                    typed,
                                                    parsed_by_source,
                                                )
                                            });
                                            let uses = index.references.get(&symbol)?;
                                            // The actual capture and its one later reset are
                                            // the only allowed direct uses of this slot.
                                            let [first, second] = uses.as_slice() else {
                                                return None;
                                            };
                                            let reset = match (*first, *second) {
                                                (capture, reset) if capture == capture_span => {
                                                    reset
                                                }
                                                (reset, capture) if capture == capture_span => {
                                                    reset
                                                }
                                                _ => return None,
                                            };
                                            if reset.start() <= capture_span.start() {
                                                return None;
                                            }
                                            let for_span = index.containing_for(
                                                symbol.source_unit(),
                                                parsed,
                                                capture_span,
                                            )?;
                                            if binding.end() > for_span.start()
                                                || !span_contains(instance.span(), for_span)
                                                || !span_contains(for_span, reset)
                                            {
                                                return None;
                                            }
                                            *index
                                                .writes
                                                .get(&(symbol.source_unit(), span_key(reset)))?
                                        },
                                    )
                                    .map(|()| capture_layout::CapturedLayout::Pointer)
                                })
                            })
                            .flatten()
                            .or_else(|| {
                                if let Some((parent_span, nested::ThinChild::IdleProvider { single })) = thin_parent {
                                    let direct = (|| {
                                    let unit = names.names().source_units().get(symbol.source_unit().index())?;
                                    let declaration = unit.resolution().symbols().get(symbol.symbol().index())?;
                                    let &(_, _, VariableKind::Val, initializer) = locals.get(&declaration.span().start())? else { return None; };
                                    let leaf = closures.get(&(instance.source_token(), UnitExpressionId::new(symbol.source_unit(), initializer)))?;
                                    if leaf.environment.is_some() || !leaf.captures.is_empty()
                                        || !matches!(module.type_kind(leaf.callable), Some(crate::ssa::model::SsaTypeKind::FunctionPointer { .. }))
                                        || module.type_ownership(leaf.callable) != Some(crate::ssa::model::Ownership::MoveOnly)
                                    { return None; }
                                    owned_pointer_capture_layout(parsed, (names, typed, owned), locals, symbol, concrete,
                                        (instance.span(), parent_span), |_| None).map(|()| capture_layout::CapturedLayout::Pointer)
                                    })();
                                    if direct.is_some() || !single { return direct; }
                                }
                                capture_layout::owned_thin_choice(
                                    module,
                                    parsed,
                                    (&closures, instance.source_token()),
                                    (names, typed, owned),
                                    locals,
                                    symbol,
                                    concrete,
                                    (instance.span(), thin_parent.map_or(capture_span, |(span, _)| span)),
                                    || {
                                        let index = mutable_layout.get_or_insert_with(|| {
                                            MutablePointerLayoutFacts::index(
                                                names,
                                                typed,
                                                parsed_by_source,
                                            )
                                        });
                                        index
                                            .references
                                            .get(&symbol)
                                            .is_some_and(|uses| uses.as_slice() == [capture_span])
                                    },
                                )
                            });
                        if thin_parent.is_some() && checked.is_none() {
                            return Err(lowering_error(
                                LoweringErrorKind::UnsupportedNode,
                                capture_span,
                            ));
                        }
                        checked
                    } else if capture.mode() == ClosureCaptureMode::Shared
                        && capture.effect() == ClosureCaptureEffect::Borrow
                        && capture_layout::unit_callable(typed, concrete)
                    {
                        let locals = local_initializers
                            .entry(instance.source_unit())
                            .or_insert_with(|| capture_layout::local_initializers(parsed));
                        capture_layout::shared_callable_literal(
                            (&closures, instance.source_token()),
                            (names, typed, owned),
                            locals,
                            symbol,
                            concrete,
                            (instance.span(), capture_span),
                        )
                    } else {
                        None
                    };
                    let (ty, callable_view) = capture_layout::lower(
                        module,
                        types,
                        typed,
                        concrete,
                        capture_span,
                        checked,
                    )?;
                    let (ty, callable_view, concrete_view_source) = if capture.mode()
                        == ClosureCaptureMode::Shared
                        && thin_parent.is_none()
                        && let Some(view) = callable_view
                    {
                        (view, None, Some(ty))
                    } else {
                        (ty, callable_view, None)
                    };
                    let (mode, storage) = match capture.mode() {
                        ClosureCaptureMode::Owned => (SsaCaptureMode::Owned, ty),
                        ClosureCaptureMode::Shared => (
                            SsaCaptureMode::Shared,
                            capture_layout::shared_capture_storage(module, ty, span)?,
                        ),
                    };
                    environment_fields.push(storage);
                    capture_types.push(ClosureCaptureType { mode, ty });
                    captures.push(CapturePlan {
                        symbol,
                        unit_ty: concrete,
                        ty,
                        storage,
                        callable_view,
                        concrete_view_source,
                        mode: capture.mode(),
                        effect: capture.effect(),
                        span: capture.reference_span(),
                    });
                }
                let identity = format!(
                    "unit.lambda.f{}.s{}.e{}",
                    ordinal,
                    instance.source_unit().index(),
                    expression.index()
                );
                let signature = crate::ssa::model::CallableSignature {
                    parameters: callable_parameter_types.clone(),
                    returns: callable_returns.clone(),
                    never_returns,
                };
                let (callable, environment, thunk_parameters) = if captures.is_empty() {
                    let callable = module
                        .add_function_pointer_signature(signature)
                        .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
                    (callable, None, callable_parameter_types)
                } else {
                    let (callable, environment, params) = declaration::environment(
                        module,
                        &identity,
                        signature,
                        callable_parameter_types,
                        environment_fields,
                        capture_types,
                        span,
                    )?;
                    (callable, Some(environment), params)
                };
                if closures
                    .insert(
                        (instance.source_token(), id),
                        CallableLayout {
                            enclosing,
                            identity,
                            returns: callable_returns,
                            parameters: thunk_parameters,
                            source_unit: instance.source_unit(),
                            callable,
                            environment,
                            body: *body,
                            span,
                            parameter_symbols,
                            parameter_modes,
                            return_type,
                            result_expression,
                            captures,
                            substitutions: instance.substitutions().clone(),
                            static_self: instance.key().static_self(),
                        },
                    )
                    .is_some()
                {
                    return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
                }
            }
            if alternative_site.is_some() && !alternative.contains_key(&instance.source_token()) {
                return Err(lowering_error(
                    LoweringErrorKind::MissingFact,
                    instance.span(),
                ));
            }
        }
        Ok(closures)
    }

    fn direct_reference_symbol(
        parsed: &lang_frontend::parser::ParsedFile,
        expression: ExpressionId,
        references: &BTreeMap<(usize, usize), UnitSymbolId>,
    ) -> Option<UnitSymbolId> {
        let node = parsed.ast().expressions().get(expression).ok()?;
        match node.payload() {
            Expression::Name => references.get(&span_key(node.span())).copied(),
            Expression::Group { expression } => {
                direct_reference_symbol(parsed, *expression, references)
            }
            _ => None,
        }
    }
}
