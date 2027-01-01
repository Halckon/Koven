//! Scoped recurrence uses the normal worklist and only the matched concrete declaration.
use super::*;
use crate::ssa::{
    model::{Ownership, SsaTypeKind},
    refine::{
        NamedRotationInputs, RefineTypes,
        build::nullable_recurrence::{Recurrence, emit},
    },
    unit_lower::planned_body::PlannedBodyContext,
};
use lang_frontend::{
    ownership_checking::{SealedNullableLoop, UnitDropPoint, UnitDropTarget, UnitLoanTarget},
    parser::LiteralKind,
    type_checking::{BuiltinType, UnitCallableTarget, UnitItemId, UnitTypeKind},
};

pub(in crate::ssa::unit_lower) fn lower(
    context: &PlannedBodyContext<'_>,
    module: &mut Module,
    types: &mut UnitTypeLowering,
    plan: &FunctionPlan,
    receipt: &SealedNullableLoop,
) -> Result<(), LoweringError> {
    let span = plan.instance.span();
    let bad = || lowering_error(LoweringErrorKind::MissingFact, span);
    let site = receipt.site();
    let item = UnitItemId::new(plan.instance.source_unit(), plan.function_item);
    let token = plan.instance.source_token();
    let typed = context.typed;
    let owned = context.owned;
    if item != site.item
        || plan.instance.key().target() != UnitCallableTarget::Declaration(site.owner)
        || plan.receiver.is_some()
        || plan.inout_parameter.is_some()
        || context.source_plan.source(token) != Some(plan.instance.key())
    {
        return Err(bad());
    }
    let (step, _carried) = receipt.actions();
    let (write, rhs, overwrite) = receipt.overwrite_site();
    if write != site.writes[0]
        || overwrite.point() != UnitDropPoint::AfterExpression(rhs)
        || overwrite.target() != UnitDropTarget::Named(site.saved)
    {
        return Err(bad());
    }
    let template = owned.iteration(site.provider).ok_or_else(bad)?;
    let Some(UnitLoanTarget::Place(source)) = template.source() else {
        return Err(bad());
    };
    let [flags] = plan.parameter_symbols.as_slice() else {
        return Err(bad());
    };
    if !source.is_root() || source.root() != *flags || site.provider_source.1 != *flags {
        return Err(bad());
    }
    let callable = context
        .callable_plans
        .get(&(plan.id, site.formation))
        .ok_or_else(bad)?;
    let [capture] = callable.captures.as_slice() else {
        return Err(bad());
    };
    if callable.scope != plan.id
        || callable.source_token != token
        || callable.source_unit != item.source_unit()
        || callable.expression != site.formation
        || capture.symbol != site.backing.0
        || capture.mode != ClosureCaptureMode::Owned
        || capture.effect != ClosureCaptureEffect::Move
        || capture.callable_view.is_some()
        || capture.concrete_view_source.is_some()
    {
        return Err(bad());
    }

    let parsed = context.parsed_by_source[item.source_unit().index()];
    let ast = parsed.ast();
    // Lexical recognition runs only in the sealed frontend selector. The
    // lowering side checks physical symbol, source token, and declaration IDs.
    let expression = |id: UnitExpressionId| {
        if id.source_unit() != item.source_unit() {
            return Err(bad());
        }
        ast.expressions().get(id.expression()).map_err(|_| bad())
    };
    let (body, condition) = site.iteration_body;
    if body.source_unit() != item.source_unit()
        || step
            .iter()
            .any(|row| row.0 != UnitDropPoint::AfterStatement(body))
    {
        return Err(bad());
    }
    let body_node = ast.statements().get(body.statement()).map_err(|_| bad())?;
    let route = context
        .source_plan
        .call_site(token, site.reader.0)
        .ok_or_else(bad)?;
    let target = route.dispatch_key().ok_or_else(bad)?;
    if target.target() != UnitCallableTarget::Declaration(site.reader.1)
        || !route.delegation().is_empty()
        || !context.function_ids.contains_key(target)
    {
        return Err(bad());
    }
    let ctor = expression(site.backing.1)?;
    let literal = expression(site.backing.2)?;
    let Expression::Literal(LiteralKind::Integer(kind)) = literal.payload() else {
        return Err(bad());
    };
    let magnitude = lang_frontend::type_checking::integer_literal_magnitude(
        context.sources.slice(literal.span()).map_err(|_| bad())?,
        *kind,
    )
    .and_then(|n| i128::try_from(n).ok())
    .ok_or_else(bad)?;
    let ctor_type = typed
        .container_construction(site.backing.1)
        .ok_or_else(bad)?;
    let int = typed.types().builtin(BuiltinType::Int).ok_or_else(bad)?;
    let flag = typed
        .types()
        .builtin(BuiltinType::Boolean)
        .ok_or_else(bad)?;
    if ctor_type.element_type() != int
        || typed.types().get(flag) != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        || template.descriptor().element_type() != flag
    {
        return Err(bad());
    }
    let constructor_element = types.intern(module, typed, int, span)?;
    let flag_ty = types.intern(module, typed, flag, span)?;
    let flags_ty = types.intern(module, typed, template.descriptor().source_type(), span)?;
    let backing_list = types.intern(module, typed, ctor_type.container_type(), span)?;
    let Some(SsaTypeKind::ConcreteClosure {
        captures,
        signature,
        ..
    }) = module.type_kind(callable.callable)
    else {
        return Err(bad());
    };
    if !matches!(captures.as_slice(), [field] if field.mode == SsaCaptureMode::Owned && field.ty == backing_list)
        || !signature.parameters.is_empty()
        || !signature.returns.is_empty()
        || signature.never_returns
        || capture.ty != backing_list
        || capture.storage != backing_list
        || module.type_ownership(callable.callable) != Some(Ownership::MoveOnly)
    {
        return Err(bad());
    }
    let aggregate = module
        .add_aggregate_type(
            format!("$local.nullable.loop.{}", plan.id.index()),
            vec![callable.callable],
        )
        .map_err(|_| bad())?;
    let nullable = module
        .add_inline_nullable_type(aggregate)
        .map_err(|_| bad())?;
    if module.inline_nullable(nullable) != Some((aggregate, false)) {
        return Err(bad());
    }

    let rec = Recurrence {
        provider: site.provider,
        flags: *flags,
        element: site.element,
        flag_ty,
        flags_ty,
        constructor_element,
        backing_list,
        concrete: callable.callable,
        thunk: callable.thunk,
        aggregate,
        nullable,
        null: expression(site.null_seed)?.span(),
        read_flag: expression(condition)?.span(),
        constructor: ctor.span(),
        literal: (magnitude, literal.span()),
        formation: expression(site.formation)?.span(),
        overwrite: expression(rhs)?.span(),
        take: expression(site.take)?.span(),
        invoke: expression(site.call)?.span(),
        body_end: body_node.span(),
    };
    let provider_source_span = expression(site.provider_source.0)?.span();
    let references = BTreeMap::from([(
        (provider_source_span.start(), provider_source_span.end()),
        *flags,
    )]);
    let declarations = BTreeMap::new();
    let empty = BTreeMap::new();
    let named = NamedRotationInputs {
        sources: context.sources,
        parsed,
        typed,
        source_unit: item.source_unit(),
        scope: site.scope.statement(),
        span,
        parameters: &plan.parameter_symbols,
        declarations: &declarations,
        references: &references,
        callables: &empty,
    };
    let types = RefineTypes {
        type_ids: types.type_ids(),
        heap_payloads: types.heap_payloads(),
        field_indices: types.field_indices(),
        enum_payloads: types.enum_payloads(),
        map_results: &module.map_results,
        nullable_maps: &module.nullable_maps,
        ssa_types: &module.types,
        scoped_owner_type: None,
    };
    let function = module.functions.get_mut(plan.id.index()).ok_or_else(bad)?;
    emit(&named, &types, template, rec, function)?;
    // This sealed named emitter returns before the ordinary completion hook.
    // Record only successful Refine emission for this already planned identity.
    #[cfg(test)]
    super::super::compatibility_census::completed("refine", function);
    #[cfg(feature = "project-route-observation-test-support")]
    super::super::generated_source_identity::project::refined(function, None);
    Ok(())
}
