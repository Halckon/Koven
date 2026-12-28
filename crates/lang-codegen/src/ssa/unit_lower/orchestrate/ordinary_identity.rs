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
    )
}
