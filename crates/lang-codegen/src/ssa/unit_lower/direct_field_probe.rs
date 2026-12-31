//! Observe actual complete ordinary declarations for RCB08. This does not
//! return an incomplete Program, enable a route, or attest an emitted body.
use super::*;
use crate::ssa::{
    lowering_support::{callable_instances::CallableKey, parsed_by_source_unit},
    model::{ClosureCaptureMode, Ownership, SsaTypeKind},
    unit_plan::direct_owned_field::{Request, complete_plan},
};
use lang_frontend::ownership_checking::OwnedCompilationUnitView;

pub(in crate::ssa) fn observe(
    view: &OwnedCompilationUnitView<'_, '_>,
    request: Request,
) -> Result<(), LoweringError> {
    let complete = complete_plan(view, request)?;
    let parsed = parsed_by_source_unit(view.inputs(), view.names())?;
    let typed = view.types();
    let formation_span = parsed[request.formation.source_unit().index()]
        .ast()
        .expressions()
        .get(request.formation.expression())
        .map_err(|_| LoweringError {
            kind: LoweringErrorKind::MissingFact,
            span: None,
        })?
        .span();
    let missing = || lowering_error(LoweringErrorKind::MissingFact, formation_span);
    if complete.source != request {
        return Err(missing());
    }
    let mut program = Program::default();
    let id = program.add_module("direct-field-declarations");
    let module = program.module_mut(id).ok_or_else(missing)?;
    let declared = planned_declarations::declare(
        module,
        &parsed,
        view.names(),
        typed,
        view.ownership(),
        complete.plan,
    )?;
    let fact = declared
        .source_plan
        .direct_owned_field_probe()
        .ok_or_else(missing)?;
    if fact.source != request
        || fact.owner != complete.owner
        || fact.callable != complete.callable
        || fact.capture_type != complete.capture_type
        || fact.deinit != complete.deinit
        || declared.source_plan.callable(fact.callable)
            != Some(&CallableKey::Lambda {
                owner: fact.owner,
                expression: request.formation,
            })
    {
        return Err(missing());
    }
    let capture = *declared
        .types
        .type_ids()
        .get(&fact.capture_type)
        .ok_or_else(missing)?;
    let owner = *declared
        .types
        .type_ids()
        .get(&request.holder_type)
        .ok_or_else(missing)?;
    let int = *declared
        .types
        .type_ids()
        .get(
            &typed
                .types()
                .builtin(BuiltinType::Int)
                .ok_or_else(missing)?,
        )
        .ok_or_else(missing)?;
    let callable =
        declared
            .callable_abi
            .token_type(&declared.source_plan, fact.callable, formation_span)?;
    let Some(SsaTypeKind::HeapOwner {
        payload: Some(payload),
        boxed: false,
        ..
    }) = module.type_kind(owner)
    else {
        return Err(missing());
    };
    let Some(SsaTypeKind::HeapOwner {
        payload: Some(resource_payload),
        boxed: false,
        ..
    }) = module.type_kind(capture)
    else {
        return Err(missing());
    };
    let Some(SsaTypeKind::ConcreteClosure {
        signature,
        environment,
        captures,
        ..
    }) = module.type_kind(callable)
    else {
        return Err(missing());
    };
    let [slot] = captures.as_slice() else {
        return Err(missing());
    };
    let constructor_span = parsed[request.constructor.source_unit().index()]
        .ast()
        .expressions()
        .get(request.constructor.expression())
        .map_err(|_| missing())?
        .span();
    let declaration_span = view
        .names()
        .names()
        .index()
        .declarations()
        .get(request.holder_declaration.index())
        .ok_or_else(missing)?
        .name_span();
    let field_type = typed
        .aggregate_projection(request.projection)
        .ok_or_else(missing)?
        .ty();
    if !matches!(module.type_kind(*payload), Some(SsaTypeKind::Aggregate{fields,..}) if fields.as_slice()==[callable])
        || !matches!(module.type_kind(*resource_payload), Some(SsaTypeKind::Aggregate{fields,..}) if fields.as_slice()==[int])
        || !matches!(module.type_kind(*environment), Some(SsaTypeKind::Aggregate{fields,..}) if fields.as_slice()==[capture])
        || module.type_ownership(owner) != Some(Ownership::MoveOnly)
        || module.type_origin(owner)
            != Some(crate::ssa::model::TypeOrigin {
                primary: constructor_span,
                declaration: declaration_span,
            })
        || module.type_origin(*payload) != module.type_origin(owner)
        || slot.mode != ClosureCaptureMode::Owned
        || slot.ty != capture
        || !signature.parameters.is_empty()
        || signature.returns != [int]
        || signature.never_returns
        || declared
            .types
            .field_indices()
            .get(&(request.holder_type, request.field))
            != Some(&0)
        || declared.types.heap_payloads().get(&owner) != Some(payload)
        || declared.types.type_ids().contains_key(&field_type)
        || declared
            .types
            .stored_callables()
            .types()
            .contains_key(&field_type)
    {
        return Err(missing());
    }
    let caller = *declared
        .function_ids
        .get(&UnitFunctionInstanceKey::for_entry(request.caller))
        .ok_or_else(missing)?;
    let deinit = *declared
        .function_ids
        .get(&fact.deinit)
        .ok_or_else(missing)?;
    let [actual_deinit] = declared
        .plans
        .iter()
        .filter(|row| row.instance.key() == &fact.deinit)
        .collect::<Vec<_>>()[..]
    else {
        return Err(missing());
    };
    let resource = module.function(deinit).ok_or_else(missing)?;
    let closure = declared
        .callable_plans
        .get(&(caller, request.formation))
        .ok_or_else(missing)?;
    let thunk = module.function(closure.thunk).ok_or_else(missing)?;
    let actual_refine = closure::refine_callables(&declared.callable_plans, caller);
    let refine = actual_refine.get(&request.formation).ok_or_else(missing)?;
    let [captured] = refine.captures.as_slice() else {
        return Err(missing());
    };

    let [resource_entry] = resource.blocks.as_slice() else {
        return Err(missing());
    };
    let [thunk_entry] = thunk.blocks.as_slice() else {
        return Err(missing());
    };
    let [resource_argument] = resource_entry.parameters.as_slice() else {
        return Err(missing());
    };
    let [environment_argument] = thunk_entry.parameters.as_slice() else {
        return Err(missing());
    };
    if actual_deinit.id != deinit
        || resource.origin != Origin::Source(actual_deinit.instance.span())
        || module.deinit(capture) != Some(deinit)
        || module.deinit(owner).is_some()
        || resource.entity(*resource_argument).map(|row| row.ty)
            != Some(EntityType::Loan {
                kind: LoanKind::Shared,
                target: capture,
            })
        || closure.source_token != fact.owner
        || closure.expression != request.formation
        || closure.scope != caller
        || refine.callable != callable
        || refine.thunk != closure.thunk
        || captured.symbol != request.captured
        || captured.unit_ty != fact.capture_type
        || captured.ty != capture
        || captured.mode != lang_frontend::ownership_checking::ClosureCaptureMode::Owned
        || captured.effect != lang_frontend::ownership_checking::ClosureCaptureEffect::Move
        || captured.borrow_kind.is_some()
        || captured.captured_view.is_some()
        || captured.checked_callable_layout
        || closure.callable != callable
        || closure.environment != Some(*environment)
        || thunk.origin != Origin::Source(formation_span)
        || thunk.return_types != [int]
        || thunk.entity(*environment_argument).map(|row| row.ty)
            != Some(EntityType::Loan {
                kind: LoanKind::Shared,
                target: *environment,
            })
        || !resource_entry.instructions.is_empty()
        || resource_entry.terminator.is_some()
        || !thunk_entry.instructions.is_empty()
        || thunk_entry.terminator.is_some()
    {
        return Err(missing());
    }
    println!(
        "RCB08 actual declarations owner={owner:?} field={:?} payload={payload:?} token={:?} callable={callable:?} environment={environment:?} thunk={:?} resource={capture:?} deinit={deinit:?}",
        request.field, fact.callable, closure.thunk
    );
    Ok(())
}

mod emitted;
pub(in crate::ssa) use emitted::{
    OwnedReturnSource, exercise, verify_ordinary, verify_ordinary_owned_returns,
};
