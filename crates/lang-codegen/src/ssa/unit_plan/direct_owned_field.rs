//! Exact source-qualified direct-field planning and private diagnostic proof.
//! The caller supplies an already authenticated exact source occurrence from the
//! same sealed ordinary view; this stage consumes the actual planner/arena and
//! deinit reachability. A type-only Result payload key is never created.
use super::*;
mod ordinary;
use lang_frontend::{
    name_resolution::{ScopeKind, SymbolKind, UnitReferenceTarget},
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, ConstructionDeliveryKind, ConstructionRootKind,
        OwnedCompilationUnitView, UnitCallableOrigin, UnitClosureCaptureSource, UnitDropPoint,
        UnitDropTarget,
    },
    parser::{Expression, FunctionBody, FunctionForm, Statement, StringPart, VariableKind},
    type_checking::{UnitAggregateProjectionReceiver, UnitConstructionTarget, UnitStatementId},
};
pub(in crate::ssa) use ordinary::nominate;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct Request {
    pub(in crate::ssa) caller: DeclarationId,
    pub(in crate::ssa) captured: UnitSymbolId,
    pub(in crate::ssa) resource_ctor: UnitExpressionId,
    pub(in crate::ssa) holder: UnitSymbolId,
    pub(in crate::ssa) holder_type: UnitTypeId,
    pub(in crate::ssa) holder_declaration: DeclarationId,
    pub(in crate::ssa) field: UnitSymbolId,
    pub(in crate::ssa) formation: UnitExpressionId,
    pub(in crate::ssa) constructor: UnitExpressionId,
    pub(in crate::ssa) projection: UnitExpressionId,
    pub(in crate::ssa) invoke: UnitExpressionId,
    pub(in crate::ssa) lexical_exit: UnitStatementId,
}

/// Dedicated nominal field identity, bound to a real callable instance.
/// Not a function-type keyed stored-callable recipe.
#[derive(Debug, PartialEq, Eq)]
#[cfg(test)]
pub(in crate::ssa) struct Receipt {
    pub(in crate::ssa) source: Request,
    pub(in crate::ssa) owner: SourceToken,
    pub(in crate::ssa) callable: CallableToken,
    pub(in crate::ssa) partial_plan: UnitCallablePlan,
    pub(in crate::ssa) capture_type: UnitTypeId,
    pub(in crate::ssa) deinit: UnitFunctionInstanceKey,
}

#[derive(Debug)]
struct AuthenticatedSource {
    capture_type: UnitTypeId,
    return_type: UnitTypeId,
    deinit_owner: DeclarationId,
    #[cfg(test)]
    formation_span: Span,
}

fn authenticate_request(
    view: &OwnedCompilationUnitView<'_, '_>,
    request: Request,
    ordinary_lexical_proven: bool,
) -> Result<AuthenticatedSource, LoweringError> {
    let names = view.names();
    let typed = view.types();
    let owned = view.ownership();
    let parsed = parsed_by_source_unit(view.inputs(), names)?;
    let missing = || LoweringError {
        kind: LoweringErrorKind::MissingFact,
        span: None,
    };
    let source_unit = request.formation.source_unit();
    let selected = *parsed.get(source_unit.index()).ok_or_else(missing)?;
    // Keep the actual formation lookup in every build; its span is needed
    // only by the independent test probe below.
    let formation = selected
        .ast()
        .expressions()
        .get(request.formation.expression())
        .map_err(|_| missing())?;
    #[cfg(not(test))]
    let _ = formation;
    if !owned.deferred().is_empty()
        || [
            request.resource_ctor,
            request.constructor,
            request.projection,
            request.invoke,
        ]
        .iter()
        .any(|id| id.source_unit() != source_unit)
        || [request.captured, request.holder, request.field]
            .iter()
            .any(|id| id.source_unit() != source_unit)
        || request.lexical_exit.source_unit() != source_unit
        || request.captured == request.holder
    {
        return Err(missing());
    }
    let source_roster = names
        .names()
        .index()
        .source_units()
        .get(source_unit.index())
        .ok_or_else(missing)?;
    let source_names = names
        .names()
        .source_units()
        .get(source_unit.index())
        .ok_or_else(missing)?;
    if source_roster.id() != source_unit
        || source_roster.source_id() != selected.source_id()
        || source_names.source_unit() != source_unit
    {
        return Err(missing());
    }
    // Bind both actual initializer IDs to their lexical owner markers in this
    // caller. A second same-nominal constructor elsewhere is not a receipt.
    let lexical = || -> Option<()> {
        let index = names.names().index();
        let row = index.declarations().get(request.caller.index())?;
        if row.id() != request.caller
            || row.source_unit() != source_unit
            || row.kind() != SymbolKind::Function
        {
            return None;
        }
        let resolution = source_names.resolution();
        let caller_symbol = names.names().declaration_symbol(request.caller)?;
        let symbol = |id: UnitSymbolId| {
            (id.source_unit() == source_unit).then_some(())?;
            let row = resolution.symbols().get(id.symbol().index())?;
            (row.id() == id.symbol() && !row.is_synthetic()).then_some(row)
        };
        let caller_record = symbol(caller_symbol)?;
        let scope = resolution.scopes().get(caller_record.scope().index())?;
        if caller_record.kind() != SymbolKind::Function
            || caller_record.span() != row.name_span()
            || scope.kind() != ScopeKind::File
            || scope.parent().is_some()
        {
            return None;
        }
        let ast = selected.ast();
        let Item::Function {
            extension_receiver: None,
            type_parameters,
            parameters,
            form,
            ..
        } = ast.items().get(row.root()).ok()?.payload()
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
        let [captured, holder, read, tail] = elements.as_slice() else {
            return None;
        };
        let local = |stmt, binding, initializer| {
            let Statement::LocalVariable { declaration } =
                ast.statements().get(stmt).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name: NameMarker::Present(marker),
                initializer: value,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            let record = symbol(binding)?;
            (record.kind() == SymbolKind::Variable
                && record.span() == *marker
                && UnitExpressionId::new(source_unit, *value) == initializer
                && owned.formed_owned_locals().contains(&binding))
            .then_some(())
        };
        local(*captured, request.captured, request.resource_ctor)?;
        local(*holder, request.holder, request.constructor)?;
        let print = |stmt| {
            let Statement::Expression { expression } = ast.statements().get(stmt).ok()?.payload()
            else {
                return None;
            };
            let call = UnitExpressionId::new(source_unit, *expression);
            let descriptor = typed.call(call)?;
            if !descriptor.prints_line()
                || descriptor.aborts()
                || owned.call_may_dispatch(call) != Some(true)
            {
                return None;
            }
            let Expression::Call { arguments, .. } =
                ast.expressions().get(*expression).ok()?.payload()
            else {
                return None;
            };
            let [argument] = arguments.as_slice() else {
                return None;
            };
            let Expression::String { parts } =
                ast.expressions().get(argument.value).ok()?.payload()
            else {
                return None;
            };
            Some(parts.as_slice())
        };
        let [StringPart::Interpolation { expression, .. }] = print(*read)? else {
            return None;
        };
        if request.invoke != UnitExpressionId::new(source_unit, *expression)
            || request.lexical_exit != UnitStatementId::new(source_unit, body)
            || !matches!(print(*tail)?, [StringPart::Text(_)])
        {
            return None;
        }
        Some(())
    };
    if !ordinary_lexical_proven {
        lexical().ok_or_else(missing)?;
    }

    let expr = |id: UnitExpressionId| selected.ast().expressions().get(id.expression()).ok();
    let Expression::Member {
        receiver,
        safe: false,
        ..
    } = expr(request.projection).ok_or_else(missing)?.payload()
    else {
        return Err(missing());
    };
    let receiver = UnitExpressionId::new(source_unit, *receiver);
    let receiver_node = expr(receiver).ok_or_else(missing)?;
    let [reference] = names
        .names()
        .references_at(source_unit, receiver_node.span())
    else {
        return Err(missing());
    };
    let Expression::Call {
        callee, arguments, ..
    } = expr(request.invoke).ok_or_else(missing)?.payload()
    else {
        return Err(missing());
    };
    if !matches!(receiver_node.payload(), Expression::Name)
        || *reference.target() != UnitReferenceTarget::Symbol(request.holder)
        || typed.symbol_type(request.holder) != Some(request.holder_type)
        || UnitExpressionId::new(source_unit, *callee) != request.projection
        || !arguments.is_empty()
    {
        return Err(missing());
    }
    let nominal = typed
        .signatures()
        .declaration(request.holder_declaration)
        .and_then(|row| row.nominal())
        .ok_or_else(missing)?;
    let [field] = nominal.fields() else {
        return Err(missing());
    };
    let ctor = typed
        .construction(request.constructor)
        .ok_or_else(missing)?;
    let [arg] = ctor.arguments() else {
        return Err(missing());
    };
    let [sole] = typed
        .constructions()
        .iter()
        .filter(|row| row.target() == ctor.target())
        .collect::<Vec<_>>()[..]
    else {
        return Err(missing());
    };
    if sole.expression() != request.constructor {
        return Err(missing());
    }

    let projection = typed
        .aggregate_projection(request.projection)
        .ok_or_else(missing)?;
    let invoke = typed.call(request.invoke).ok_or_else(missing)?;
    let Some(UnitTypeKind::Function {
        move_only: true,
        parameters,
        return_type,
    }) = typed.types().get(field.ty())
    else {
        return Err(missing());
    };
    let return_type = *return_type;
    if !parameters.is_empty()
        || typed.expression_type(request.formation) != Some(field.ty())
        || typed.expression_type(request.invoke) != Some(return_type)
        || invoke.return_type() != return_type
        || invoke.result_source() != lang_frontend::type_checking::CallableResultSource::Owned
    {
        return Err(missing());
    }
    if nominal.kind() != NominalKind::Class
        || nominal.has_deinit()
        || !nominal.type_parameters().is_empty()
        || field.symbol() != request.field
        || ctor.target() != UnitConstructionTarget::Nominal(request.holder_declaration)
        || ctor.result_type() != request.holder_type
        || (
            arg.parameter_index(),
            arg.evaluation_index(),
            arg.parameter_symbol(),
            arg.parameter_type(),
            arg.argument(),
        ) != (0, 0, Some(request.field), field.ty(), request.formation)
        || projection.receiver() != UnitAggregateProjectionReceiver::Expression(receiver)
        || projection.field() != request.field
        || projection.ty() != field.ty()
        || invoke.target() != UnitCallTarget::FunctionValue
        || !invoke.arguments().is_empty()
        || owned.call_may_dispatch(request.invoke) != Some(true)
        || owned
            .callable_origin(request.formation)
            .map(|row| row.origin())
            != Some(UnitCallableOrigin::Lambda(request.formation))
    {
        return Err(missing());
    }
    let [construction] = owned
        .construction_plans()
        .iter()
        .filter(|row| row.construction() == request.constructor)
        .collect::<Vec<_>>()[..]
    else {
        return Err(missing());
    };
    let [delivery] = construction.deliveries() else {
        return Err(missing());
    };
    let obligation = construction.root_obligation().ok_or_else(missing)?;
    if construction.target() != ctor.target()
        || construction.terminating_operand().is_some()
        || (
            delivery.construction(),
            delivery.argument(),
            delivery.parameter_index(),
            delivery.parameter_symbol(),
            delivery.evaluation_index(),
            delivery.kind(),
        ) != (
            request.constructor,
            request.formation,
            0,
            Some(request.field),
            0,
            ConstructionDeliveryKind::DeliverTemporary,
        )
        || obligation.construction() != request.constructor
        || obligation.result_type() != request.holder_type
        || obligation.kind() != ConstructionRootKind::HeapOwner
    {
        return Err(missing());
    }

    let [capture] = owned.captures_of(request.formation).collect::<Vec<_>>()[..] else {
        return Err(missing());
    };
    if capture.source() != UnitClosureCaptureSource::Symbol(request.captured)
        || capture.mode() != ClosureCaptureMode::Owned
        || capture.effect() != ClosureCaptureEffect::Move
        || capture.borrow_kind().is_some()
        || typed.symbol_type(request.captured) != Some(capture.ty())
        || !owned.lambda_was_entered(request.formation)
        || owned.closure(request.formation).is_none()
    {
        return Err(missing());
    }
    let Some(UnitTypeKind::Nominal {
        declaration,
        arguments,
    }) = typed.types().get(capture.ty())
    else {
        return Err(missing());
    };
    let deinit_owner = *declaration;
    let resource_ctor = typed
        .construction(request.resource_ctor)
        .ok_or_else(missing)?;
    if resource_ctor.target() != UnitConstructionTarget::Nominal(deinit_owner)
        || resource_ctor.result_type() != capture.ty()
    {
        return Err(missing());
    }
    let descriptor = typed
        .signatures()
        .declaration(deinit_owner)
        .and_then(|row| row.nominal())
        .and_then(|row| row.deinit())
        .ok_or_else(missing)?;
    let [drop] = owned
        .drops()
        .iter()
        .filter(|row| row.target() == UnitDropTarget::Named(request.holder))
        .collect::<Vec<_>>()[..]
    else {
        return Err(missing());
    };
    if !arguments.is_empty()
        || descriptor.owner() != deinit_owner
        || descriptor.receiver_type() != capture.ty()
        || drop.point() != UnitDropPoint::AfterStatement(request.lexical_exit)
        || drop.value_origin()
            != source_names
                .resolution()
                .symbols()
                .get(request.holder.symbol().index())
                .ok_or_else(missing)?
                .span()
        || drop.is_conditional_temporary()
        || owned
            .drops()
            .iter()
            .any(|row| row.target() == UnitDropTarget::Named(request.captured))
    {
        return Err(missing());
    }

    Ok(AuthenticatedSource {
        capture_type: capture.ty(),
        return_type,
        deinit_owner,
        #[cfg(test)]
        formation_span: formation.span(),
    })
}

#[cfg(test)]
pub(in crate::ssa) fn probe(
    view: &OwnedCompilationUnitView<'_, '_>,
    request: Request,
) -> Result<Receipt, LoweringError> {
    let auth = authenticate_request(view, request, false)?;
    let names = view.names();
    let typed = view.types();
    let owned = view.ownership();
    let parsed = parsed_by_source_unit(view.inputs(), names)?;
    let source_unit = request.formation.source_unit();
    let selected = *parsed.get(source_unit.index()).ok_or(LoweringError {
        kind: LoweringErrorKind::MissingFact,
        span: Some(auth.formation_span),
    })?;
    let span = auth.formation_span;
    let missing = || LoweringError {
        kind: LoweringErrorKind::MissingFact,
        span: Some(span),
    };
    let templates = collect_templates(names, typed, &parsed)?;
    let by_target = templates
        .iter()
        .enumerate()
        .map(|(i, row)| (row.target, i))
        .collect::<BTreeMap<_, _>>();
    if by_target.len() != templates.len() {
        return Err(missing());
    }
    let key = UnitFunctionInstanceKey::for_entry(request.caller);
    let template = &templates[*by_target.get(&key.target()).ok_or_else(missing)?];
    if template.source_unit != source_unit
        || !span_contains(template.span, span)
        || template.deinit
        || template.owner.is_some()
        || !template.type_parameters.is_empty()
    {
        return Err(missing());
    }

    let mut planner = CallablePlanner::new(names, &parsed, typed, owned, &templates, &by_target);
    let owner = planner.reserve_source(&key, template.span)?;
    let mut pending = BTreeSet::new();
    let callable =
        planner.nominate_direct_field_probe(owner, request.formation, &mut pending, span)?;
    assert!(
        pending.is_empty(),
        "no function-pointer or other helper expansion"
    );
    // The same existing deinit planner as the ordinary worklist.
    deinit::plan_instance_deinits(
        typed,
        owned,
        names,
        selected,
        template,
        &key,
        &BTreeMap::new(),
        &mut pending,
    )?;
    let expected = UnitFunctionInstanceKey::for_deinit(auth.deinit_owner);
    assert_eq!(
        pending,
        BTreeSet::from([expected.clone()]),
        "exact captured resource deinit only"
    );
    Ok(Receipt {
        source: request,
        owner,
        callable,
        partial_plan: planner.into_direct_field_partial_plan(),
        capture_type: auth.capture_type,
        deinit: expected,
    })
}

/// Constructed only after the real source and resource proof on this ordinary
/// view. No caller may inject an arbitrary selected lambda into the worklist.
#[derive(Debug)]
pub(in crate::ssa) struct WorklistRequest {
    source: Request,
    invocations: Vec<(UnitExpressionId, UnitExpressionId)>,
    capture_type: UnitTypeId,
    return_type: UnitTypeId,
    deinit: UnitFunctionInstanceKey,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ssa) struct PlannedField {
    pub(in crate::ssa) source: Request,
    invocations: Vec<(UnitExpressionId, UnitExpressionId)>,
    pub(in crate::ssa) owner: SourceToken,
    pub(in crate::ssa) callable: CallableToken,
    pub(in crate::ssa) capture_type: UnitTypeId,
    pub(in crate::ssa) return_type: UnitTypeId,
    pub(in crate::ssa) deinit: UnitFunctionInstanceKey,
}

impl PlannedField {
    pub(in crate::ssa) fn invocation(&self, call: UnitExpressionId) -> Option<Request> {
        let [(projection, invoke)] = self
            .invocations
            .iter()
            .filter(|(_, invoke)| *invoke == call)
            .copied()
            .collect::<Vec<_>>()[..]
        else {
            return None;
        };
        Some(Request {
            projection,
            invoke,
            ..self.source
        })
    }
}

impl WorklistRequest {
    pub(in crate::ssa::unit_plan) fn is_caller(&self, key: &UnitFunctionInstanceKey) -> bool {
        key == &UnitFunctionInstanceKey::for_entry(self.source.caller)
    }

    pub(in crate::ssa::unit_plan) const fn source(&self) -> Request {
        self.source
    }

    pub(in crate::ssa::unit_plan) fn freeze(
        &self,
        owner: SourceToken,
        callable: CallableToken,
    ) -> PlannedField {
        PlannedField {
            source: self.source,
            invocations: self.invocations.clone(),
            owner,
            callable,
            capture_type: self.capture_type,
            return_type: self.return_type,
            deinit: self.deinit.clone(),
        }
    }
}

/// A complete actual normal worklist and frozen concrete field receipt. This
/// stays private: a later coupled layout/body/verifier driver must consume it.
#[derive(Debug)]
pub(in crate::ssa) struct CompletePlan {
    pub(in crate::ssa) plan: UnitInstancePlan,
    #[cfg(test)]
    pub(in crate::ssa) source: Request,
    #[cfg(test)]
    pub(in crate::ssa) owner: SourceToken,
    #[cfg(test)]
    pub(in crate::ssa) callable: CallableToken,
    #[cfg(test)]
    pub(in crate::ssa) capture_type: UnitTypeId,
    #[cfg(test)]
    pub(in crate::ssa) deinit: UnitFunctionInstanceKey,
}

#[cfg(test)]
pub(in crate::ssa) fn complete_plan(
    view: &OwnedCompilationUnitView<'_, '_>,
    source: Request,
) -> Result<CompletePlan, LoweringError> {
    let auth = authenticate_request(view, source, false)?;
    complete_plan_for(view, source, auth, vec![(source.projection, source.invoke)])
}

pub(in crate::ssa) fn ordinary_plan(
    view: &OwnedCompilationUnitView<'_, '_>,
    authority: ordinary::OrdinaryAuthority,
) -> Result<UnitInstancePlan, LoweringError> {
    let complete = complete_plan_for(
        view,
        authority.source,
        authority.auth,
        authority.invocations,
    )?;
    Ok(complete.plan)
}

fn complete_plan_for(
    view: &OwnedCompilationUnitView<'_, '_>,
    source: Request,
    auth: AuthenticatedSource,
    invocations: Vec<(UnitExpressionId, UnitExpressionId)>,
) -> Result<CompletePlan, LoweringError> {
    let parsed = parsed_by_source_unit(view.inputs(), view.names())?;
    let request = WorklistRequest {
        source,
        invocations: invocations.clone(),
        capture_type: auth.capture_type,
        return_type: auth.return_type,
        deinit: UnitFunctionInstanceKey::for_deinit(auth.deinit_owner),
    };
    let plan = super::plan_unit_root_set_inner(
        &parsed,
        view.names(),
        view.types(),
        view.ownership(),
        &[source.caller],
        MAX_UNIT_GENERIC_INSTANCES,
        true,
        None,
        None,
        None,
        Some(request),
    )?;
    let fact = plan.callables.direct_field.as_ref().ok_or(LoweringError {
        kind: LoweringErrorKind::MissingFact,
        span: None,
    })?;
    use crate::ssa::lowering_support::callable_instances::CallableKey;
    if fact.source != source || fact.invocations != invocations || fact.capture_type != auth.capture_type || fact.return_type != auth.return_type
        || fact.deinit != UnitFunctionInstanceKey::for_deinit(auth.deinit_owner)
        // Compare the actual source key and actual callable in this arena.
        || plan.callables.source(fact.owner) != Some(&UnitFunctionInstanceKey::for_entry(source.caller))
        || plan.callables.callable(fact.callable) != Some(&CallableKey::Lambda { owner: fact.owner, expression: source.formation })
        || plan.instances.iter().filter(|row| row.key() == &fact.deinit).count() != 1
        || plan.instances.iter().filter(|row| row.source_token() == fact.owner && row.key() == &UnitFunctionInstanceKey::for_entry(source.caller)).count() != 1
    {
        return Err(LoweringError {
            kind: LoweringErrorKind::MissingFact,
            span: None,
        });
    }
    #[cfg(test)]
    let (owner, callable, capture_type, deinit) = (
        fact.owner,
        fact.callable,
        fact.capture_type,
        fact.deinit.clone(),
    );
    Ok(CompletePlan {
        plan,
        #[cfg(test)]
        source,
        #[cfg(test)]
        owner,
        #[cfg(test)]
        callable,
        #[cfg(test)]
        capture_type,
        #[cfg(test)]
        deinit,
    })
}
