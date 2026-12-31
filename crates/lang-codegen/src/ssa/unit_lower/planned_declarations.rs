//! Signature-first shared declaration/layout stage; no body or publication authority.
use super::*;
use crate::ssa::unit_plan::UnitInstancePlan;

pub(super) struct DeclaredUnit {
    pub(super) types: type_lower::UnitTypeLowering,
    pub(super) function_ids: BTreeMap<UnitFunctionInstanceKey, FunctionId>,
    pub(super) callable_returns: BTreeMap<FunctionId, SsaTypeId>,
    pub(super) plans: Vec<FunctionPlan>,
    pub(super) source_plan: crate::ssa::unit_plan::UnitCallablePlan,
    pub(super) callable_abi: callable_abi::CallableAbi,
    pub(super) rotating: closure::rotating_outer::Plans,
    pub(super) mixed_owned_breaks: closure::mixed_owned_wrapper::BreakPairs,
    pub(super) mixed_owned_wrappers: closure::mixed_owned_wrapper::Pairs,
    pub(super) alternative_owned: closure::alternative_owned::Choices,
    pub(super) previous_choices: closure::previous_choice_preflight::Choices,
    pub(super) guarded_plans: closure::guarded_layout::GuardedPlans,
    pub(super) direct_borrowed: closure::direct_borrowed::Declarations,
    pub(super) callable_plans: BTreeMap<closure::CallablePlanKey, closure::CallablePlan>,
}
// A module ABI prepared by the declaration/type phase, not body authority.
pub(super) struct CheckedFunctionSignature {
    pub(super) name: String,
    pub(super) receiver: Option<EntityType>,
    pub(super) has_extension_receiver: bool,
    pub(super) return_types: Vec<SsaTypeId>,
    pub(super) parameter_types: Vec<EntityType>,
    pub(super) result_builtin: Option<BuiltinType>,
    pub(super) borrow_return: Option<lang_frontend::type_checking::BorrowReturnOrigin>,
    pub(super) span: Span,
}

/// Register the actual function and entry parameter entities for an already checked ABI.
/// Carrier facts and callable layout obligations stay with the declaration driver.
pub(super) fn register_checked_function_signature(
    module: &mut crate::ssa::model::Module,
    signature: CheckedFunctionSignature,
) -> Result<FunctionId, LoweringError> {
    let origin = Origin::Source(signature.span);
    let id = match signature.receiver {
        Some(receiver) => {
            module.add_instance_function(signature.name, receiver, signature.return_types, origin)
        }
        None => module.add_function(signature.name, signature.return_types, origin),
    }
    .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, signature.span))?;
    let function = module
        .function_mut(id)
        .expect("new unit function must exist");
    function.never_returns = signature.result_builtin == Some(BuiltinType::Nothing);
    function
        .add_block(signature.parameter_types, Origin::Source(signature.span))
        .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, signature.span))?;
    if let Some(borrow) = signature.borrow_return {
        function.borrow_return = Some(match borrow {
            lang_frontend::type_checking::BorrowReturnOrigin::Receiver
                if signature.receiver.is_some() || signature.has_extension_receiver =>
            {
                0
            }
            other => crate::ssa::borrow_result_support::source_index(other, signature.span)?,
        });
    }
    Ok(id)
}

pub(super) fn declare(
    module: &mut crate::ssa::model::Module,
    parsed_by_source: &[&ParsedFile],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    instance_plan: UnitInstancePlan,
) -> Result<DeclaredUnit, LoweringError> {
    let (instances, runtime_type_demands, source_plan) = instance_plan.into_parts();
    let mut types = type_lower::UnitTypeLowering::new(names);
    let mut function_ids = BTreeMap::new();
    let mut callable_returns = BTreeMap::new();
    let mut plans = Vec::new();
    *types.stored_callables_mut() = closure::stored::collect(
        parsed_by_source,
        &instances,
        &source_plan,
        names,
        typed,
        owned,
    )?;
    type_plan::intern_map_result_types(module, parsed_by_source, &instances, typed, &mut types)?;
    type_plan::intern_range_get_or_null_results(
        module,
        parsed_by_source,
        &instances,
        typed,
        &mut types,
    )?;
    let mut previous_choices = closure::previous_choice_preflight::Choices::new();
    let mut alternative_owned = closure::alternative_owned::Choices::new();
    let mut mixed = closure::mixed_owned_wrapper::Pending::default();
    let mut rotating = closure::rotating_outer::Plans::new();
    let mut guarded_plans = closure::guarded_layout::GuardedPlans::new();
    let mut direct_borrowed = closure::direct_borrowed::Layouts::new();
    let callable_layouts = closure::layout::declare(
        module,
        parsed_by_source,
        &instances,
        Some(&source_plan),
        names,
        typed,
        owned,
        &mut types,
        &mut guarded_plans,
        &mut previous_choices,
        &mut alternative_owned,
        &mut rotating,
        &mut mixed,
        Some(&mut direct_borrowed),
    )?;
    let mut callable_abi = callable_abi::CallableAbi::declare(
        module,
        &instances,
        &source_plan,
        &callable_layouts,
        typed,
        &mut types,
    )?;

    #[cfg(test)]
    if let Some(field) = source_plan.direct_owned_field_probe() {
        // The holder's nominal storage has the constructor origin, not the
        // nested lambda formation or its captured owner.
        let constructor = field.source.constructor;
        let span = parsed_by_source
            .get(constructor.source_unit().index())
            .and_then(|file| file.ast().expressions().get(constructor.expression()).ok())
            .ok_or(LoweringError {
                kind: LoweringErrorKind::MissingFact,
                span: None,
            })?
            .span();
        types.intern_direct_field_probe(module, typed, &source_plan, &callable_abi, span)?;
        let function = typed
            .expression_type(field.source.formation)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let view = callable_abi::view_type(module, typed, &mut types, function, span)?;
        callable_abi.record_direct_field_view(field.owner, view);
    }
    for (ty, span) in source_plan.prefix_views() {
        let view = callable_abi::view_type(module, typed, &mut types, ty, span)?;
        callable_abi.record_view(ty, view);
    }
    for (source_ordinal, instance) in instances.into_iter().enumerate() {
        if instance.key().deinit_owner().is_some() {
            let plan = callable_abi::declare_deinit(
                module,
                parsed_by_source,
                names,
                typed,
                &mut types,
                instance,
            )?;
            function_ids.insert(plan.instance.key().clone(), plan.id);
            plans.push(plan);
            continue;
        }
        let callable = unit_callable_signature(typed, instance.key().target())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, instance.span()))?;
        let parsed = parsed_by_source
            .get(instance.source_unit().index())
            .copied()
            .ok_or(LoweringError {
                kind: LoweringErrorKind::MissingFact,
                span: None,
            })?;
        let (function_item, item, _) = unwrap_modified(parsed, instance.item())?;
        let Item::Function { form, .. } = item else {
            return Err(lowering_error(
                LoweringErrorKind::MissingFact,
                instance.span(),
            ));
        };
        let body = match form {
            FunctionForm::Explicit {
                body: FunctionBody::Expression { expression, .. },
                ..
            } => FunctionPlanBody::Expression(expression),
            FunctionForm::ImplicitUnitBlock(block)
            | FunctionForm::Explicit {
                body: FunctionBody::Block(block),
                ..
            } => FunctionPlanBody::Block(block),
            FunctionForm::ImplicitUnitAbsent
            | FunctionForm::Explicit {
                body: FunctionBody::Absent,
                ..
            } => {
                return Err(lowering_error(
                    LoweringErrorKind::UnsupportedNode,
                    instance.span(),
                ));
            }
        };
        let receiver = match (callable.receiver(), instance.owner()) {
            (Some(receiver), Some(owner)) => {
                let concrete = resolve_concrete_type(
                    typed,
                    receiver.ty(),
                    instance.substitutions(),
                    instance.key().static_self(),
                    receiver.declaration_span(),
                )?;
                let ty = types.intern(module, typed, concrete, receiver.declaration_span())?;
                let entity_type = match receiver.mode() {
                    ParameterMode::Value => EntityType::Value(ty),
                    ParameterMode::Borrow => EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: ty,
                    },
                    ParameterMode::Inout => EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        target: ty,
                    },
                };
                Some(ReceiverPlan {
                    owner,
                    mode: receiver.mode(),
                    template_ty: receiver.ty(),
                    ty: concrete,
                    entity_type,
                    origin: receiver.declaration_span(),
                })
            }
            (None, None) => None,
            (Some(_), None)
                if callable.range_extension().is_some()
                    || callable.trusted_extension().is_some() =>
            {
                None
            }
            (Some(receiver), None) => {
                return Err(lowering_error(
                    LoweringErrorKind::MissingFact,
                    receiver.declaration_span(),
                ));
            }
            (None, Some(owner))
                if typed
                    .signatures()
                    .declaration(owner)
                    .and_then(|declaration| declaration.nominal())
                    .is_some_and(|nominal| {
                        nominal
                            .companion_members()
                            .iter()
                            .any(|member| member.target() == callable.target())
                    }) =>
            {
                None
            }
            (None, Some(_)) => {
                return Err(lowering_error(
                    LoweringErrorKind::MissingFact,
                    instance.span(),
                ));
            }
        };
        let mut parameter_symbols = Vec::with_capacity(callable.parameters().len());
        let mut inout_parameter = None;
        let mut parameter_types =
            Vec::with_capacity(callable.parameters().len() + usize::from(receiver.is_some()));
        if let Some(receiver) = receiver {
            parameter_types.push(receiver.entity_type);
        }
        let extension = callable
            .range_extension()
            .map(|binding| {
                (
                    binding.receiver_type(),
                    binding.receiver_span(),
                    ParameterMode::Borrow,
                )
            })
            .or_else(|| {
                callable.trusted_extension().map(|binding| {
                    (
                        binding.receiver_type(),
                        binding.receiver_span(),
                        binding.receiver_mode(),
                    )
                })
            });
        if let Some((receiver_type, receiver_span, receiver_mode)) = extension {
            let symbol = callable
                .extension_receiver_symbol()
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, instance.span()))?;
            let concrete = resolve_concrete_type(
                typed,
                receiver_type,
                instance.substitutions(),
                instance.key().static_self(),
                receiver_span,
            )?;
            let target = types.intern(module, typed, concrete, receiver_span)?;
            parameter_symbols.push(symbol);
            if receiver_mode == ParameterMode::Inout {
                inout_parameter.get_or_insert(receiver_span);
            }
            parameter_types.push(EntityType::Loan {
                kind: match receiver_mode {
                    ParameterMode::Inout => LoanKind::Exclusive,
                    _ => LoanKind::Shared,
                },
                target,
            });
        }
        for parameter in callable.parameters() {
            let symbol = parameter
                .symbol()
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, parameter.span()))?;
            let concrete = resolve_concrete_type(
                typed,
                parameter.ty(),
                instance.substitutions(),
                instance.key().static_self(),
                parameter.span(),
            )?;
            let scoped_ty = if let Some(receipt) =
                source_plan.scoped_worker(instance.key()).filter(|receipt| {
                    receipt
                        .at_argument(parameter_types.len())
                        .is_some_and(|formal| formal.formal == symbol)
                }) {
                Some(type_plan::scoped_owned_parameter(
                    module,
                    typed,
                    receipt,
                    symbol,
                    concrete,
                    parameter.mode(),
                    &parameter_types,
                    parameter.span(),
                )?)
            } else {
                None
            };
            let thin = source_plan.thin_owned_worker(instance.key());
            let staged = super::ordinary_identity_abi::parameter(
                module,
                &mut types,
                typed,
                &source_plan,
                &callable_abi,
                &instance,
                symbol,
                concrete,
                parameter.mode(),
                parameter_types.len(),
                scoped_ty.is_some() || thin.is_some(),
                parameter.span(),
            )?;
            let ty = if let Some(staged) = staged {
                staged
            } else if let Some(thin) = thin {
                let refuse = || lowering_error(LoweringErrorKind::MissingFact, parameter.span());
                if scoped_ty.is_some()
                    || thin.delivery.destination().1 != symbol
                    || parameter.mode() != ParameterMode::Value
                    || !parameter_types.is_empty()
                    || instance.key().callable_arguments() != [(0, thin.token)]
                {
                    return Err(refuse());
                }
                let result = thin.delivery.result_type();
                if callable.return_type() != result
                    || callable.result_source()
                        != lang_frontend::type_checking::CallableResultSource::Owned
                    || !matches!(typed.types().get(concrete),
                        Some(UnitTypeKind::Function { move_only: true, parameters, return_type })
                            if parameters.is_empty() && *return_type == result)
                {
                    return Err(refuse());
                }
                let result = types.intern(module, typed, result, parameter.span())?;
                let physical =
                    callable_abi.token_type(&source_plan, thin.token, parameter.span())?;
                if !matches!(module.type_kind(physical),
                    Some(crate::ssa::model::SsaTypeKind::FunctionPointer { signature })
                        if signature.parameters.is_empty() && signature.returns == [result] && !signature.never_returns
                ) {
                    return Err(refuse());
                }
                physical
            } else if let Some(scoped_ty) = scoped_ty {
                scoped_ty
            } else if matches!(
                typed.types().get(concrete),
                Some(UnitTypeKind::Function { .. })
            ) {
                if parameter.mode() == ParameterMode::Borrow {
                    let view = callable_abi::view_type(
                        module,
                        typed,
                        &mut types,
                        concrete,
                        parameter.span(),
                    )?;
                    callable_abi.record_view(concrete, view);
                    view
                } else if parameter.mode() == ParameterMode::Value
                    && parameter_types.is_empty()
                    && source_plan.is_pending_owned_instance(instance.key())
                {
                    let [(0, token)] = instance.key().callable_arguments() else {
                        return Err(lowering_error(
                            LoweringErrorKind::MissingFact,
                            parameter.span(),
                        ));
                    };
                    let physical =
                        callable_abi.token_type(&source_plan, *token, parameter.span())?;
                    if !matches!(module.type_kind(physical),
                        Some(crate::ssa::model::SsaTypeKind::ConcreteClosure { captures, .. })
                        if matches!(captures.as_slice(), [field] if field.mode == crate::ssa::model::ClosureCaptureMode::Owned))
                    {
                        return Err(lowering_error(
                            LoweringErrorKind::InvalidModel,
                            parameter.span(),
                        ));
                    }
                    physical
                } else {
                    return Err(lowering_error(
                        LoweringErrorKind::UnsupportedNode,
                        parameter.span(),
                    ));
                }
            } else {
                types.intern(module, typed, concrete, parameter.span())?
            };
            parameter_symbols.push(symbol);
            if parameter.mode() == ParameterMode::Inout {
                inout_parameter.get_or_insert(parameter.span());
            }
            parameter_types.push(match parameter.mode() {
                ParameterMode::Value => EntityType::Value(ty),
                ParameterMode::Borrow => EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: ty,
                },
                // Only the refinement layer lowers Inout parameters (SPEC-0358); a body left on
                // the per-family path is rejected below.
                ParameterMode::Inout => EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    target: ty,
                },
            });
        }
        let return_type = resolve_concrete_type(
            typed,
            callable.return_type(),
            instance.substitutions(),
            instance.key().static_self(),
            instance.span(),
        )?;
        let mut callable_return = None;
        let result_builtin = builtin_type(typed, return_type);
        let return_types = if matches!(
            result_builtin,
            Some(BuiltinType::Unit | BuiltinType::Nothing)
        ) {
            Vec::new()
        } else {
            vec![if matches!(
                typed.types().get(return_type),
                Some(UnitTypeKind::Function { .. })
            ) {
                let returned = callable_abi.return_type(
                    &source_plan,
                    instance.source_token(),
                    instance.span(),
                )?;
                callable_return = Some(returned);
                returned
            } else {
                types.intern(module, typed, return_type, instance.span())?
            }]
        };
        let mut name = instance_function_name(names, &instance)?;
        if !instance.key().callable_arguments().is_empty() {
            name.push_str(&format!(".callable{source_ordinal}"));
        }
        let id = register_checked_function_signature(
            module,
            CheckedFunctionSignature {
                name,
                receiver: receiver.map(|receiver| receiver.entity_type),
                has_extension_receiver: extension.is_some(),
                return_types,
                parameter_types,
                result_builtin,
                borrow_return: callable.borrow_return().map(|contract| contract.origin()),
                span: instance.span(),
            },
        )?;
        if let Some(returned) = callable_return {
            callable_returns.insert(id, returned);
        }
        if let lang_frontend::type_checking::CallableResultSource::Carrier(contract) =
            callable.result_source()
        {
            let index = match contract.origin() {
                lang_frontend::type_checking::BorrowReturnOrigin::Parameter(index) => index,
                lang_frontend::type_checking::BorrowReturnOrigin::Receiver
                    if callable.range_extension().is_some() =>
                {
                    0
                }
                _ => {
                    return Err(lowering_error(
                        LoweringErrorKind::UnsupportedNode,
                        instance.span(),
                    ));
                }
            };
            if !owned
                .borrow_results()
                .range_return_origins()
                .iter()
                .any(|fact| fact.declaration_span() == contract.marker_span())
            {
                return Err(lowering_error(
                    LoweringErrorKind::MissingFact,
                    instance.span(),
                ));
            }
            module
                .function_mut(id)
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, instance.span()))?
                .carrier_return = Some(index);
        }
        function_ids.insert(instance.key().clone(), id);
        plans.push(FunctionPlan {
            id,
            instance,
            function_item,
            body,
            receiver,
            parameter_symbols,
            inout_parameter,
            return_type,
        });
    }

    // 保持既有 signature-first 类型编号；body-only type 只在全部函数签名建立后追加。
    for plan in &plans {
        type_plan::intern_body_scalar_types(
            module,
            parsed_by_source[plan.instance.source_unit().index()],
            &plan.instance,
            typed,
            &mut types,
        )?;
        type_plan::intern_formed_nullable_local_types(
            module,
            parsed_by_source[plan.instance.source_unit().index()],
            plan,
            names,
            typed,
            owned,
            &mut types,
        )?;
    }
    if !guarded_plans.is_empty() {
        let callers = plans
            .iter()
            .map(|plan| (plan.instance.source_token(), plan.id))
            .collect::<BTreeMap<_, _>>();
        for arm in guarded_plans.values_mut() {
            arm.plan.scope = *callers
                .get(&arm.plan.source_token)
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, arm.plan.span))?;
        }
    }
    let (mixed_owned_wrappers, mixed_owned_breaks) = mixed.finish(
        module,
        &source_plan,
        &callable_layouts,
        &function_ids,
        &callable_returns,
    )?;
    let callable_plans = closure::declare(module, &plans, callable_layouts)?;
    let direct_borrowed =
        closure::direct_borrowed::declare(module, &function_ids, &source_plan, direct_borrowed)?;
    for plan in callable_plans.values() {
        type_plan::intern_lambda_formed_nullable_map_types(
            module,
            parsed_by_source[plan.source_unit.index()],
            plan,
            names,
            typed,
            owned,
            &mut types,
        )?;
    }
    for (ty, demand) in runtime_type_demands {
        let materialized = types.type_ids().contains_key(&ty);
        match demand {
            UnitRuntimeTypeDemand::InstanceKeyOnly if materialized => {
                return Err(LoweringError {
                    kind: LoweringErrorKind::InvalidModel,
                    span: None,
                });
            }
            UnitRuntimeTypeDemand::RuntimeLayoutRequired if !materialized => {
                return Err(LoweringError {
                    kind: LoweringErrorKind::InvalidModel,
                    span: None,
                });
            }
            UnitRuntimeTypeDemand::InstanceKeyOnly
            | UnitRuntimeTypeDemand::RuntimeLayoutRequired => {}
        }
    }

    // 就地调用 `Result` 函数载荷时，借出的也是 callable view。
    let stored = types.stored_callables().types().clone();
    for &ty in stored.keys() {
        if !callable_abi.views().contains_key(&ty) {
            let span = plans
                .first()
                .map(|plan| plan.instance.span())
                .ok_or(LoweringError {
                    kind: LoweringErrorKind::MissingFact,
                    span: None,
                })?;
            let view = callable_abi::view_type(module, typed, &mut types, ty, span)?;
            callable_abi.record_view(ty, view);
        }
    }
    callable_abi.record_stored(stored);
    let declared = DeclaredUnit {
        types,
        function_ids,
        callable_returns,
        plans,
        source_plan,
        callable_abi,
        guarded_plans,
        previous_choices,
        mixed_owned_breaks,
        mixed_owned_wrappers,
        alternative_owned,
        rotating,
        direct_borrowed,
        callable_plans,
    };
    if let Some(authored) = declared.source_plan.staged_identity_authored()? {
        super::ordinary_identity_abi::check_identity_declarations(
            module,
            parsed_by_source,
            names,
            typed,
            &declared,
            authored,
        )?;
    }
    Ok(declared)
}
