//! Declaration-only gate for the exact RCB05 private ordinary worklist.
//! Real emitted bodies still need dedicated Refine and independent SSA proof;
//! this module never returns a partially emitted Program or authorizes LLVM.
use super::*;
#[cfg(test)]
use crate::ssa::unit_plan::UnitInstancePlan;
use crate::ssa::{
    lowering_support::callable_instances::CallableToken,
    model::{ClosureCaptureMode, Module, SsaTypeKind},
    unit_plan::{
        UnitCallablePlan, UnitPlannedInstance, ordinary_identity_candidate::AuthoredIdentity,
    },
};

#[allow(clippy::too_many_arguments)]
pub(super) fn parameter(
    module: &mut Module,
    types: &mut type_lower::UnitTypeLowering,
    typed: &CompilationUnitTypes,
    plan: &UnitCallablePlan,
    abi: &callable_abi::CallableAbi,
    instance: &UnitPlannedInstance,
    symbol: UnitSymbolId,
    concrete: UnitTypeId,
    mode: ParameterMode,
    position: usize,
    other_route: bool,
    span: Span,
) -> Result<Option<SsaTypeId>, LoweringError> {
    let Some((authored, token)) = plan.staged_identity_abi(instance.key(), span)? else {
        return Ok(None);
    };
    let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
    if other_route
        || position != 0
        || mode != ParameterMode::Value
        || symbol != authored.source.formal
        || concrete != authored.source.concrete
        || span != authored.formal_parameter_span
        || instance.span() != authored.worker_item_span
        || instance.owner().is_some()
    {
        return Err(missing());
    }
    let physical = checked_layout(module, types, typed, plan, abi, authored, token)?;
    if abi.return_type(plan, instance.source_token(), span)? != physical {
        return Err(missing());
    }
    Ok(Some(physical))
}

// Layout must come from the actual selected Lambda token, and contain only
// the authored resource owner: no erased/scoped/view descriptor or pointer.
fn checked_layout(
    module: &Module,
    types: &type_lower::UnitTypeLowering,
    typed: &CompilationUnitTypes,
    plan: &UnitCallablePlan,
    abi: &callable_abi::CallableAbi,
    authored: AuthoredIdentity,
    token: CallableToken,
) -> Result<SsaTypeId, LoweringError> {
    let missing = || lowering_error(LoweringErrorKind::MissingFact, authored.formation_span);
    let capture = typed
        .symbol_type(authored.source.captured)
        .ok_or_else(missing)?;
    let int = typed
        .types()
        .builtin(BuiltinType::Int)
        .ok_or_else(missing)?;
    let Some(UnitTypeKind::Nominal {
        declaration,
        arguments,
    }) = typed.types().get(capture)
    else {
        return Err(missing());
    };
    let nominal = typed
        .signatures()
        .declaration(*declaration)
        .and_then(|row| row.nominal())
        .ok_or_else(missing)?;
    let [field] = nominal.fields() else {
        return Err(missing());
    };
    let ctor = typed
        .construction(authored.source.constructor)
        .ok_or_else(missing)?;
    if typed.is_resource_type(capture) != Some(true)
        || !arguments.is_empty()
        || nominal.kind() != lang_frontend::type_checking::NominalKind::Class
        || !nominal.has_deinit()
        || !nominal.type_parameters().is_empty()
        || field.symbol() != authored.source.projected_field
        || field.ty() != int
        || ctor.expression() != authored.source.constructor
        || ctor.target()
            != lang_frontend::type_checking::UnitConstructionTarget::Nominal(*declaration)
        || ctor.result_type() != capture
    {
        return Err(missing());
    }
    let capture_type = *types.type_ids().get(&capture).ok_or_else(missing)?;
    let int_type = *types.type_ids().get(&int).ok_or_else(missing)?;
    let physical = abi.token_type(plan, token, authored.formation_span)?;
    let Some(SsaTypeKind::ConcreteClosure {
        captures,
        signature,
        environment,
        ..
    }) = module.type_kind(physical)
    else {
        return Err(missing());
    };
    let [field] = captures.as_slice() else {
        return Err(missing());
    };
    let Some(SsaTypeKind::HeapOwner {
        payload: Some(payload),
        boxed: false,
        ..
    }) = module.type_kind(capture_type)
    else {
        return Err(missing());
    };
    if field.mode != ClosureCaptureMode::Owned
        || field.ty != capture_type
        || !matches!(module.type_kind(*payload),Some(SsaTypeKind::Aggregate {fields,..}) if fields.as_slice()==[int_type])
        || module.type_ownership(capture_type) != Some(crate::ssa::model::Ownership::MoveOnly)
        || module.type_ownership(physical) != Some(crate::ssa::model::Ownership::MoveOnly)
        || !signature.parameters.is_empty()
        || signature.returns != [int_type]
        || signature.never_returns
        || !matches!(module.type_kind(*environment), Some(SsaTypeKind::Aggregate{fields,..}) if fields.as_slice()==[capture_type])
    {
        return Err(missing());
    }
    Ok(physical)
}

#[cfg(test)]
pub(in crate::ssa) fn observe_ordinary_identity_declarations(
    parsed: &[&ParsedFile],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    plan: UnitInstancePlan,
    authored: AuthoredIdentity,
) -> Result<(), LoweringError> {
    let missing = || lowering_error(LoweringErrorKind::MissingFact, authored.worker_item_span);
    let mut program = Program::default();
    let module_id = program.add_module("identity-declarations");
    let module = program.module_mut(module_id).ok_or_else(missing)?;
    let declared = super::planned_declarations::declare(module, parsed, names, typed, owned, plan)?;
    if declared.source_plan.staged_identity_authored()? != Some(authored) {
        return Err(missing());
    }
    // The actual declaration driver already authenticated this plan once;
    // discard the declaration-only Program and never publish it.
    Ok(())
}

pub(super) fn check_identity_declarations(
    module: &Module,
    parsed: &[&ParsedFile],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    declared: &super::planned_declarations::DeclaredUnit,
    authored: AuthoredIdentity,
) -> Result<(), LoweringError> {
    let missing = || lowering_error(LoweringErrorKind::MissingFact, authored.worker_item_span);
    let callers = declared
        .plans
        .iter()
        .filter(|row| row.instance.key() == &UnitFunctionInstanceKey::for_entry(authored.caller))
        .collect::<Vec<_>>();
    let workers = declared
        .plans
        .iter()
        .filter(|row| {
            row.instance.key().target()
                == UnitCallableTarget::Declaration(authored.source.declaration)
        })
        .collect::<Vec<_>>();
    let ([caller], [worker]) = (callers.as_slice(), workers.as_slice()) else {
        return Err(missing());
    };
    let (actual, token) = declared
        .source_plan
        .staged_identity_abi(worker.instance.key(), authored.worker_item_span)?
        .ok_or_else(missing)?;
    if actual != authored
        || declared
            .source_plan
            .staged_identity_abi(caller.instance.key(), authored.caller_item_span)?
            .is_some()
        || declared.function_ids.get(worker.instance.key()) != Some(&worker.id)
        || declared.function_ids.get(caller.instance.key()) != Some(&caller.id)
        || worker.parameter_symbols != [authored.source.formal]
        || worker.receiver.is_some()
        || worker.inout_parameter.is_some()
        || worker.return_type != authored.source.concrete
    {
        return Err(missing());
    }
    let physical = checked_layout(
        module,
        &declared.types,
        typed,
        &declared.source_plan,
        &declared.callable_abi,
        authored,
        token,
    )?;
    if declared.callable_returns.get(&worker.id) != Some(&physical) {
        return Err(missing());
    }
    let function = module.function(worker.id).ok_or_else(missing)?;
    let [entry] = function.blocks.as_slice() else {
        return Err(missing());
    };
    let [param @ EntityId::Value(_)] = entry.parameters.as_slice() else {
        return Err(missing());
    };
    if function.origin != Origin::Source(authored.worker_item_span)
        || entry.origin != Origin::Source(authored.worker_item_span)
        || function.return_types != [physical]
        || function.receiver.is_some()
        || function.borrow_return.is_some()
        || function.carrier_return.is_some()
        || function.never_returns
        || function.entity(*param).map(|row| row.ty) != Some(EntityType::Value(physical))
        || !entry.instructions.is_empty()
        || entry.terminator.is_some()
    {
        return Err(missing());
    }
    let actual = declared
        .callable_plans
        .get(&(caller.id, authored.source.formation))
        .ok_or_else(missing)?;
    let capture = typed
        .symbol_type(authored.source.captured)
        .ok_or_else(missing)?;
    let capture_type = *declared
        .types
        .type_ids()
        .get(&capture)
        .ok_or_else(missing)?;
    let int = typed
        .types()
        .builtin(BuiltinType::Int)
        .ok_or_else(missing)?;
    let int_type = *declared.types.type_ids().get(&int).ok_or_else(missing)?;
    let thunk = module.function(actual.thunk).ok_or_else(missing)?;
    let Some(SsaTypeKind::ConcreteClosure { environment, .. }) = module.type_kind(physical) else {
        return Err(missing());
    };
    let [thunk_entry] = thunk.blocks.as_slice() else {
        return Err(missing());
    };
    let [environment_loan @ EntityId::Loan(_)] = thunk_entry.parameters.as_slice() else {
        return Err(missing());
    };
    if actual.source_token != caller.instance.source_token()
        || actual.source_unit != authored.source.formation.source_unit()
        || actual.expression != authored.source.formation
        || actual.scope != caller.id
        || actual.span != authored.formation_span
        || actual.callable != physical
        || actual.environment != Some(*environment)
        || actual.return_type != int
        || !actual.parameter_symbols.is_empty()
        || !actual.parameter_modes.is_empty()
        || !actual.staged_identity_capture_matches(authored, capture, capture_type)
        || thunk.origin != Origin::Source(authored.formation_span)
        || thunk.return_types != [int_type]
        || thunk.receiver.is_some()
        || thunk.never_returns
        || thunk.borrow_return.is_some()
        || thunk.carrier_return.is_some()
        || thunk_entry.origin != Origin::Source(authored.formation_span)
        || thunk.entity(*environment_loan).map(|row| row.ty)
            != Some(EntityType::Loan {
                kind: LoanKind::Shared,
                target: *environment,
            })
        || !thunk_entry.instructions.is_empty()
        || thunk_entry.terminator.is_some()
    {
        return Err(missing());
    }
    checked_deinit(
        module,
        parsed,
        names,
        typed,
        declared,
        authored,
        capture,
        capture_type,
    )?;
    Ok(())
}

/// A resource's deinit registration is not sufficient on its own: bind the
/// actual nominal descriptor and source-qualified declaration/body to the
/// exact emitted function and its single Shared receiver.
#[allow(clippy::too_many_arguments)]
fn checked_deinit(
    module: &Module,
    parsed: &[&ParsedFile],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    declared: &super::planned_declarations::DeclaredUnit,
    authored: AuthoredIdentity,
    capture: UnitTypeId,
    capture_type: SsaTypeId,
) -> Result<(), LoweringError> {
    let missing = || lowering_error(LoweringErrorKind::MissingFact, authored.constructor_span);
    let Some(UnitTypeKind::Nominal {
        declaration: owner,
        arguments,
    }) = typed.types().get(capture)
    else {
        return Err(missing());
    };
    if !arguments.is_empty() {
        return Err(missing());
    }
    let unit = authored.source.constructor.source_unit();
    let record = names
        .names()
        .index()
        .declarations()
        .get(owner.index())
        .ok_or_else(missing)?;
    let descriptor = typed
        .signatures()
        .declaration(*owner)
        .and_then(|row| row.nominal())
        .and_then(|row| row.deinit())
        .ok_or_else(missing)?;
    if record.id() != *owner
        || record.source_unit() != unit
        || record.name_span().source_id() != authored.constructor_span.source_id()
        || descriptor.owner() != *owner
        || descriptor.receiver_type() != capture
        || descriptor.receiver_mode() != ParameterMode::Borrow
        || descriptor.item().source_unit() != unit
        || descriptor.body().source_unit() != unit
    {
        return Err(missing());
    }
    let parsed = parsed.get(unit.index()).ok_or_else(missing)?;
    if parsed.source_id() != authored.constructor_span.source_id() {
        return Err(missing());
    }
    let item = parsed
        .ast()
        .items()
        .get(descriptor.item().item())
        .map_err(|_| missing())?;
    let Item::Deinit { body, .. } = item.payload() else {
        return Err(missing());
    };
    if *body != descriptor.body().statement() {
        return Err(missing());
    }
    let rows = declared
        .plans
        .iter()
        .filter(|row| row.instance.key().deinit_owner() == Some(*owner))
        .collect::<Vec<_>>();
    let [plan] = rows.as_slice() else {
        return Err(missing());
    };
    let expected = EntityType::Loan {
        kind: LoanKind::Shared,
        target: capture_type,
    };
    let unit_type = typed
        .types()
        .builtin(BuiltinType::Unit)
        .ok_or_else(missing)?;
    if plan.instance.source_unit() != unit
        || plan.instance.item() != descriptor.item().item()
        || plan.instance.span() != item.span()
        || plan.instance.key().target() != UnitCallableTarget::Declaration(*owner)
        || !plan.instance.key().type_arguments().is_empty()
        || !plan.instance.key().callable_arguments().is_empty()
        || plan.function_item != descriptor.item().item()
        || !matches!(plan.body, FunctionPlanBody::Block(actual) if actual==*body)
        || plan.receiver.is_none_or(|receiver| {
            receiver.owner != *owner
                || receiver.mode != ParameterMode::Borrow
                || receiver.ty != capture
                || receiver.entity_type != expected
        })
        || !plan.parameter_symbols.is_empty()
        || plan.return_type != unit_type
        || declared.function_ids.get(plan.instance.key()) != Some(&plan.id)
        || module.deinit(capture_type) != Some(plan.id)
    {
        return Err(missing());
    }
    let function = module.function(plan.id).ok_or_else(missing)?;
    let [entry] = function.blocks.as_slice() else {
        return Err(missing());
    };
    let [receiver @ EntityId::Loan(_)] = entry.parameters.as_slice() else {
        return Err(missing());
    };
    if function.origin != Origin::Source(item.span())
        || entry.origin != Origin::Source(item.span())
        || function.receiver != Some(expected)
        || function.entity(*receiver).map(|row| row.ty) != Some(expected)
        || !function.return_types.is_empty()
        || function.never_returns
        || function.borrow_return.is_some()
        || function.carrier_return.is_some()
        || !entry.instructions.is_empty()
        || entry.terminator.is_some()
    {
        return Err(missing());
    }
    Ok(())
}
