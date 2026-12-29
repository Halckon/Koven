//! Only a genuine ordinary view with its final type receipt may nominate this
//! exact full-driver route. Raw, prepared and constant paths cannot do so.
use super::*;
use lang_frontend::ownership_checking::OwnedCompilationUnitView;

#[cfg(test)]
pub(in crate::ssa) fn lower_private_identity(
    unit: &OwnedCompilationUnitView<'_, '_>,
    entry: DeclarationId,
    ingress: UnitExpressionId,
) -> Result<(Program, FunctionId), LoweringError> {
    let authority =
        crate::ssa::unit_plan::ordinary_identity_candidate::OrdinaryIdentityAuthority::from_view(
            unit,
        )?
        .ok_or(LoweringError {
            kind: LoweringErrorKind::UnsupportedNode,
            span: None,
        })?;
    let request = authority.request(entry, ingress).ok_or(LoweringError {
        kind: LoweringErrorKind::UnsupportedNode,
        span: None,
    })?;
    lower_request(unit, entry, request)
}

/// Pre-filter only the selected ordinary caller's exact local shape. No name
/// spelling identifies the worker; unrelated Units pay no fact-index or
/// template collection cost. Eligibility comes from the sealed request below.
fn candidate_ingress(
    unit: &OwnedCompilationUnitView<'_, '_>,
    entry: DeclarationId,
) -> Option<UnitExpressionId> {
    let index = unit.names().names().index();
    let declaration = index.declarations().get(entry.index())?;
    if declaration.id() != entry || declaration.kind() != SymbolKind::Function {
        return None;
    }
    let source_unit = declaration.source_unit();
    let roster = index.source_units().get(source_unit.index())?;
    if roster.id() != source_unit {
        return None;
    }
    let input = unit
        .inputs()
        .iter()
        .find(|input| input.source_id() == roster.source_id())?;
    let ast = input.parsed().ast();
    let Item::Function {
        type_parameters,
        parameters,
        form,
        extension_receiver: None,
        ..
    } = ast.items().get(declaration.root()).ok()?.payload()
    else {
        return None;
    };
    if !type_parameters.is_empty() || !parameters.is_empty() {
        return None;
    }
    let body = match form {
        FunctionForm::ImplicitUnitBlock(body)
        | FunctionForm::Explicit {
            body: FunctionBody::Block(body),
            ..
        } => *body,
        _ => return None,
    };
    let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
        return None;
    };
    let [inner, _tail] = elements.as_slice() else {
        return None;
    };
    let Statement::Block { elements } = ast.statements().get(*inner).ok()?.payload() else {
        return None;
    };
    let holder = match elements.as_slice() {
        [_, holder, _] | [_, _, holder, _] => *holder,
        _ => return None,
    };
    let Statement::LocalVariable { declaration } = ast.statements().get(holder).ok()?.payload()
    else {
        return None;
    };
    let Item::Variable {
        kind: lang_frontend::parser::VariableKind::Val,
        type_ref: Some(_),
        initializer,
        ..
    } = ast.items().get(*declaration).ok()?.payload()
    else {
        return None;
    };
    if !matches!(
        ast.expressions().get(*initializer).ok()?.payload(),
        Expression::Call { .. }
    ) {
        return None;
    }
    let ingress = UnitExpressionId::new(source_unit, *initializer);
    let call = unit.types().call(ingress)?;
    let lang_frontend::type_checking::UnitCallTarget::Declaration(target) = call.target() else {
        return None;
    };
    let target_row = index.declarations().get(target.index())?;
    (target_row.id() == target
        && target_row.source_unit() == source_unit
        && matches!(
            unit.types().types().get(call.return_type()),
            Some(UnitTypeKind::Function {
                move_only: true,
                ..
            })
        ))
    .then_some(ingress)
}

pub(in crate::ssa::unit_lower) fn try_lower_identity(
    unit: &OwnedCompilationUnitView<'_, '_>,
    entry: DeclarationId,
) -> Result<Option<(Program, FunctionId)>, LoweringError> {
    if !unit.has_final_type_receipt() {
        return Ok(None);
    }
    let Some(ingress) = candidate_ingress(unit, entry) else {
        return Ok(None);
    };
    let Some(authority) =
        crate::ssa::unit_plan::ordinary_identity_candidate::OrdinaryIdentityAuthority::from_view(
            unit,
        )?
    else {
        return Ok(None);
    };
    let Some(request) = authority.request(entry, ingress) else {
        return Ok(None);
    };
    // Once exact source receipt is nominated, any failed physical gate
    // propagates directly. Never retry unqualified Compatibility lowering.
    lower_request(unit, entry, request).map(Some)
}

fn lower_request(
    unit: &OwnedCompilationUnitView<'_, '_>,
    entry: DeclarationId,
    request: crate::ssa::unit_plan::ordinary_identity_candidate::WorklistRequest,
) -> Result<(Program, FunctionId), LoweringError> {
    let (program, roots, _) = lower_unit_roots_with_display(
        (unit.sources(), unit.inputs()),
        unit.names(),
        unit.types(),
        unit.ownership(),
        None,
        ((&[entry], false), None),
        None,
        None,
        None,
        None,
        #[cfg(test)]
        None,
        Some(request),
        #[cfg(test)]
        None,
    )?;
    let id = roots.get(&entry).copied().ok_or_else(|| {
        lowering_error(
            LoweringErrorKind::MissingFact,
            request.authored().caller_item_span,
        )
    })?;
    Ok((program, id))
}

pub(super) fn plan(
    (parsed, names, typed, owned): (
        &[&ParsedFile],
        &ValidatedCompilationUnitNames,
        &CompilationUnitTypes,
        &dyn UnitLoweringFacts,
    ),
    (entries, top_level): (&[DeclarationId], bool),
    request: crate::ssa::unit_plan::ordinary_identity_candidate::WorklistRequest,
    incompatible: bool,
) -> Result<crate::ssa::unit_plan::UnitInstancePlan, LoweringError> {
    if incompatible || entries != [request.authored().caller] {
        return Err(lowering_error(
            LoweringErrorKind::MissingFact,
            request.authored().ingress_span,
        ));
    }
    super::super::super::unit_plan::plan_unit_root_set_inner(
        parsed,
        names,
        typed,
        owned,
        entries,
        MAX_UNIT_GENERIC_INSTANCES,
        top_level,
        None,
        None,
        Some(request),
        #[cfg(test)]
        None,
    )
}

/// Join the immutable Unit source receipt to actual declared callable IDs.
/// The directional verifier receives only physical IDs, authored spans and
/// the opaque exact token; it never calls back into planning or lowering.
pub(super) fn verify_actual_identity(
    verified: &crate::ssa::verify::VerifiedProgram<'_>,
    plan: &crate::ssa::unit_plan::UnitCallablePlan,
    functions: &BTreeMap<crate::ssa::unit_plan::UnitFunctionInstanceKey, FunctionId>,
    callables: &BTreeMap<
        crate::ssa::unit_lower::closure::CallablePlanKey,
        crate::ssa::unit_lower::closure::CallablePlan,
    >,
    authored: crate::ssa::unit_plan::ordinary_identity_candidate::AuthoredIdentity,
) -> Result<
    crate::ssa::verify::VerifiedActualIdentity<
        crate::ssa::lowering_support::callable_instances::CallableToken,
    >,
    LoweringError,
> {
    use crate::ssa::{
        lowering_support::callable_instances::CallableKey,
        unit_plan::UnitFunctionInstanceKey,
        verify::{ConcreteCallable, SourceSpans},
    };
    use lang_frontend::type_checking::UnitCallableTarget;
    // Reaching the route means the actual immutable ordinary whole-program
    // verifier passed. Only tests observe the data or execute mutations.
    #[cfg(test)]
    eprintln!("RCB05 actual immutable ordinary verifier passed: authored={authored:?}");
    let fail = |_stage: &'static str| {
        #[cfg(test)]
        eprintln!("RCB05 actual immutable identity refused at {_stage}");
        crate::ssa::lowering_support::error(LoweringErrorKind::MissingFact, authored.ingress_span)
    };
    let caller_key = UnitFunctionInstanceKey::for_entry(authored.caller);
    let caller = *functions
        .get(&caller_key)
        .ok_or_else(|| fail("caller-function"))?;
    let mut workers = functions.iter().filter(|(key, _)| {
        key.target() == UnitCallableTarget::Declaration(authored.source.declaration)
    });
    let (worker_key, &worker) = workers.next().ok_or_else(|| fail("worker-function"))?;
    if workers.next().is_some() {
        return Err(fail("worker-unique"));
    }
    let (actual, token) = plan
        .staged_identity_abi(worker_key, authored.worker_item_span)?
        .ok_or_else(|| fail("worker-abi"))?;
    if actual != authored {
        return Err(fail("worker-authored"));
    }
    let thunk = callables
        .get(&(caller, authored.source.formation))
        .ok_or_else(|| fail("thunk-plan"))?;
    let Some(CallableKey::Lambda { owner, expression }) = plan.callable(token) else {
        return Err(fail("lambda-token"));
    };
    if *expression != authored.source.formation
        || plan.source(*owner) != Some(&caller_key)
        || thunk.source_token != *owner
        || thunk.expression != *expression
        || thunk.scope != caller
        || thunk.span != authored.formation_span
    {
        return Err(fail("thunk-source"));
    }
    let source = SourceSpans {
        caller: authored.caller_item_span,
        worker: authored.worker_item_span,
        formal: authored.worker_item_span,
        returned: if authored.source.return_site == authored.source.returned_formal {
            authored.worker_item_span
        } else {
            authored.return_site_span
        },
        captured: authored.constructor_span,
        capture_scalar: authored.literal_span,
        capture_value: authored.literal_value,
        formation: authored.formation_span,
        capture_reference: authored.capture_reference_span,
        member_read: authored.member_read_span,
        thunk_return: authored.formation_span,
        ingress: authored.ingress_span,
        reads: authored.read_spans,
        print: authored.print_span,
        actual_interpolation: Some([authored.print_argument_span, authored.print_space_span]),
        drop_origin: authored.drop_value_origin,
        lexical_exit: authored.lexical_scope_span,
        tail: authored.tail_span,
    };

    crate::ssa::verify::verify_actual_identity(
        verified,
        caller,
        worker,
        ConcreteCallable {
            layout: thunk.callable,
            thunk: thunk.thunk,
        },
        token,
        source,
    )
    .map_err(fail)
}
