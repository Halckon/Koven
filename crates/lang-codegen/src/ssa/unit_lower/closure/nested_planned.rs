//! Exact scoped body lowered into the assembled Unit's existing declarations.
use super::*;
use crate::ssa::{
    model::{CallableSignature, Function},
    refine::{
        NamedRotationInputs, NamedRotationThunkRole, RefineThunk, RefineThunkCapture, RefineTypes,
        emit_named_rotation_thunk,
    },
    unit_lower::{FunctionPlanBody, planned_body::PlannedBodyContext},
};
use lang_frontend::{ownership_checking::ScopedNestedCallableReceipt, type_checking::UnitItemId};

pub(in crate::ssa::unit_lower) fn lower(
    context: &PlannedBodyContext<'_>,
    module: &mut Module,
    types: &mut UnitTypeLowering,
    plan: FunctionPlan,
    receipt: &ScopedNestedCallableReceipt,
) -> Result<(), LoweringError> {
    let sources = context.sources;
    let parsed = context.parsed_by_source[plan.instance.source_unit().index()];
    let names = context.names;
    let typed = context.typed;
    let source_plan = context.source_plan;
    let functions = context.function_ids;
    let at = plan.instance.span();
    let missing = || lowering_error(LoweringErrorKind::MissingFact, at);
    let source = plan.instance.source_unit();
    let item = UnitItemId::new(source, plan.function_item);
    let lang_frontend::type_checking::UnitCallableTarget::Declaration(owner) =
        plan.instance.key().target()
    else {
        return Err(missing());
    };
    let FunctionPlanBody::Block(scope) = plan.body else {
        return Err(missing());
    };
    let (thin, [marker, moved], child, _, loan, reader) = receipt
        .authenticated(typed, owner, item)
        .ok_or_else(missing)?;
    let physical = receipt.physical(typed, owner, item).ok_or_else(missing)?;
    let (_, _, _, _, [xs, flags, _]) = physical.source();
    if plan.parameter_symbols != [xs, flags]
        || plan.receiver.is_some()
        || plan.inout_parameter.is_some()
        || plan.instance.owner().is_some()
        || !plan.instance.substitutions().is_empty()
        || functions.get(plan.instance.key()) != Some(&plan.id)
    {
        return Err(missing());
    }
    let reader_id = source_plan.checked_nested_reader(
        owner,
        plan.instance.source_token(),
        loan.call(),
        reader,
        functions,
        at,
    )?;
    let backing = types.intern(module, typed, child.ty(), at)?;
    let scalar = types.intern(module, typed, marker.ty(), at)?;
    let bool_ty = typed
        .types()
        .builtin(BuiltinType::Boolean)
        .ok_or_else(missing)?;
    types.intern(module, typed, bool_ty, at)?;
    let ast = parsed.ast();
    let identity = |role| format!("unit.nested.s{}.d{}.{role}", source.index(), owner.index());
    let lambda = |expr: UnitExpressionId| {
        let n = ast
            .expressions()
            .get(expr.expression())
            .map_err(|_| missing())?;
        let Expression::Lambda {
            body,
            parameters: ast_parameters,
            ..
        } = n.payload()
        else {
            return Err(missing());
        };
        let ty = typed.expression_type(expr).ok_or_else(missing)?;
        let Some(UnitTypeKind::Function {
            parameters,
            return_type,
            ..
        }) = typed.types().get(ty)
        else {
            return Err(missing());
        };
        if !ast_parameters.is_empty()
            || !parameters.is_empty()
            || typed.types().get(*return_type) != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        {
            return Err(missing());
        }
        Ok((
            *body,
            n.span(),
            CallableSignature {
                parameters: vec![],
                returns: vec![],
                never_returns: false,
            },
        ))
    };
    let (g_body, g_span, g_sig) = lambda(child.lambda())?;
    let child_storage = capture_layout::shared_capture_storage(module, backing, g_span)?;
    let (g_ty, g_env, g_params) = declaration::environment(
        module,
        &identity("g"),
        g_sig,
        vec![],
        vec![child_storage],
        vec![ClosureCaptureType {
            mode: SsaCaptureMode::Shared,
            ty: backing,
        }],
        g_span,
    )?;
    let g_thunk = declaration::thunk(module, &identity("g"), g_ty, vec![], g_params, g_span)?;
    let view_ty =
        crate::ssa::unit_lower::callable_abi::view_type(module, typed, types, moved.ty(), g_span)?;
    let (f_body, f_span, f_sig) = lambda(moved.lambda())?;
    let (f_ty, f_env, f_params) = declaration::environment(
        module,
        &identity("f"),
        f_sig,
        vec![],
        vec![scalar, g_ty],
        vec![
            ClosureCaptureType {
                mode: SsaCaptureMode::Owned,
                ty: scalar,
            },
            ClosureCaptureType {
                mode: SsaCaptureMode::Owned,
                ty: g_ty,
            },
        ],
        f_span,
    )?;
    let f_thunk = declaration::thunk(module, &identity("f"), f_ty, vec![], f_params, f_span)?;
    let (thin_body, thin_span, thin_sig) = lambda(thin)?;
    let (thin_ty, _, thin_params) = declaration::lambda_abi(
        module,
        &identity("thin"),
        thin_sig,
        vec![],
        vec![],
        vec![],
        thin_span,
    )?;
    let thin_thunk = declaration::thunk(
        module,
        &identity("thin"),
        thin_ty,
        vec![],
        thin_params,
        thin_span,
    )?;

    let capture = |desc: lang_frontend::ownership_checking::UnitClosureCaptureDescriptor,
                   target,
                   storage,
                   callable_view| {
        let UnitClosureCaptureSource::Symbol(symbol) = desc.source() else {
            return Err(missing());
        };
        Ok(RefineThunkCapture {
            symbol,
            ty: desc.ty(),
            target,
            captured_view: false,
            storage,
            callable_view,
            mode: desc.mode(),
            borrow_kind: desc.borrow_kind(),
            span: desc.reference_span(),
        })
    };
    let g = RefineThunk {
        mbc02_field: None,
        direct_capture_call: None,
        enclosing: None,
        expression: child.lambda(),
        body: g_body,
        result: None,
        environment: Some(g_env),
        captures: vec![capture(child, backing, child_storage, None)?],
    };
    let f = RefineThunk {
        mbc02_field: None,
        direct_capture_call: None,
        enclosing: None,
        expression: moved.lambda(),
        body: f_body,
        result: None,
        environment: Some(f_env),
        captures: vec![
            capture(marker, scalar, scalar, None)?,
            capture(moved, g_ty, g_ty, Some(view_ty))?,
        ],
    };
    let references = crate::ssa::unit_lower::symbol_references(names, source, Namespace::Value);
    let resolution = names
        .names()
        .source_units()
        .get(source.index())
        .ok_or_else(missing)?
        .resolution();
    let declarations = resolution
        .symbols()
        .iter()
        .map(|symbol| {
            let span = symbol.span();
            (
                (span.start(), span.end()),
                UnitSymbolId::new(source, symbol.id()),
            )
        })
        .collect();
    use crate::ssa::refine::{RefineCallable, RefineCapture};
    let formation_capture =
        |desc: lang_frontend::ownership_checking::UnitClosureCaptureDescriptor, ty| {
            let UnitClosureCaptureSource::Symbol(symbol) = desc.source() else {
                return Err(missing());
            };
            Ok(RefineCapture {
                symbol,
                unit_ty: desc.ty(),
                ty,
                checked_callable_layout: false,
                captured_view: None,
                mode: desc.mode(),
                borrow_kind: desc.borrow_kind(),
                effect: desc.effect(),
            })
        };
    let callables = BTreeMap::from([
        (
            thin,
            RefineCallable {
                callable: thin_ty,
                thunk: thin_thunk,
                captures: vec![],
            },
        ),
        (
            child.lambda(),
            RefineCallable {
                callable: g_ty,
                thunk: g_thunk,
                captures: vec![formation_capture(child, backing)?],
            },
        ),
        (
            moved.lambda(),
            RefineCallable {
                callable: f_ty,
                thunk: f_thunk,
                captures: vec![
                    formation_capture(marker, scalar)?,
                    formation_capture(moved, g_ty)?,
                ],
            },
        ),
    ]);

    let thin_body = RefineThunk {
        mbc02_field: None,
        direct_capture_call: None,
        enclosing: None,
        expression: thin,
        body: thin_body,
        result: None,
        environment: None,
        captures: vec![],
    };
    let inputs = NamedRotationInputs {
        sources,
        parsed,
        typed,
        source_unit: source,
        scope,
        span: at,
        parameters: &plan.parameter_symbols,
        declarations: &declarations,
        references: &references,
        callables: &callables,
    };
    let table = RefineTypes {
        type_ids: types.type_ids(),
        heap_payloads: types.heap_payloads(),
        field_indices: types.field_indices(),
        enum_payloads: types.enum_payloads(),
        map_results: &module.map_results,
        nullable_maps: &module.nullable_maps,
        ssa_types: &module.types,
        scoped_owner_type: None,
    };
    emit_preallocated_nested_body(
        &inputs,
        &table,
        receipt,
        (owner, item),
        (plan.id, reader_id),
        [(g_thunk, &g), (f_thunk, &f), (thin_thunk, &thin_body)],
        &mut module.functions,
    )
}

// Named body emission only. The caller owns ordinary source declarations;
// this path neither allocates a run/reader ID nor emits the reader body.
fn emit_preallocated_nested_body(
    inputs: &NamedRotationInputs<'_>,
    types: &RefineTypes<'_>,
    receipt: &ScopedNestedCallableReceipt,
    (owner, item): (lang_frontend::name_resolution::DeclarationId, UnitItemId),
    (owner_id, reader_id): (FunctionId, FunctionId),
    [
        (child, child_body),
        (wrapper, wrapper_body),
        (thin, thin_body),
    ]: [(FunctionId, &RefineThunk); 3],
    functions: &mut [Function],
) -> Result<(), LoweringError> {
    let missing = || lowering_error(LoweringErrorKind::MissingFact, inputs.span);
    let (_, _, _, indirect, reader_loan, _) = receipt
        .authenticated(inputs.typed, owner, item)
        .ok_or_else(missing)?;
    for (id, thunk, role) in [
        (
            child,
            child_body,
            NamedRotationThunkRole::Reader(reader_id, reader_loan),
        ),
        (
            wrapper,
            wrapper_body,
            NamedRotationThunkRole::OwnedFieldOne(indirect),
        ),
        (thin, thin_body, NamedRotationThunkRole::Thin),
    ] {
        emit_named_rotation_thunk(
            inputs,
            types,
            thunk,
            role,
            functions.get_mut(id.index()).ok_or_else(missing)?,
        )?;
    }
    crate::ssa::refine::build::nested_scope::emit(
        inputs,
        types,
        receipt,
        owner,
        item,
        functions.get_mut(owner_id.index()).ok_or_else(missing)?,
    )
}
