//! Named scope adapter for one direct Shared holder, with no generic callbacks.
use super::*;
use crate::ssa::{
    model::{
        CallableSignature, ClosureCaptureMode as SsaCaptureMode, ClosureCaptureType, FunctionId,
    },
    refine::{
        NamedRotationInputs, NamedRotationThunkRole, RefineCallable, RefineCapture, RefineThunk,
        RefineThunkCapture, RefineTypes, emit_named_rotation_thunk,
    },
    unit_lower::{
        FunctionPlan, FunctionPlanBody,
        closure::{capture_layout, declaration},
        planned_body::PlannedBodyContext,
        symbol_references,
        type_lower::UnitTypeLowering,
    },
    unit_plan::UnitFunctionInstanceKey,
};
use lang_frontend::{name_resolution::Namespace, ownership_checking::UnitDirectSharedDeclaration};
use std::collections::BTreeMap;

pub(in crate::ssa::unit_lower) fn lower(
    context: &PlannedBodyContext<'_>,
    module: &mut Module,
    types: &mut UnitTypeLowering,
    plan: FunctionPlan,
    receipt: &UnitDirectSharedDeclaration,
) -> Result<(), LoweringError> {
    let sources = context.sources;
    let parsed = context.parsed_by_source[plan.instance.source_unit().index()];
    let names = context.names;
    let typed = context.typed;
    let source_plan = context.source_plan;
    let function_ids = context.function_ids;
    let span = plan.instance.span();
    let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
    let UnitCallableTarget::Declaration(owner) = plan.instance.key().target() else {
        return Err(missing());
    };
    let source = plan.instance.source_unit();
    let item = UnitItemId::new(source, plan.function_item);
    let FunctionPlanBody::Block(scope) = plan.body else {
        return Err(missing());
    };
    if source_plan.source(plan.instance.source_token()) != Some(plan.instance.key())
        || plan.receiver.is_some()
        || plan.inout_parameter.is_some()
        || plan.instance.owner().is_some()
        || !plan.instance.substitutions().is_empty()
        || !plan.instance.key().type_arguments().is_empty()
    {
        return Err(missing());
    }
    let (_, roots, provider) = receipt
        .authenticated_identity(typed, item, owner)
        .ok_or_else(missing)?;
    let parameters = plan.parameter_symbols.as_slice();
    let shape_matches = match (parameters, receipt.outer_skip(typed, item, owner)) {
        ([xs, ys, _], None) => [*xs, *ys] == roots,
        ([xs, ys, flag, _], Some((_, expected, _))) => [*xs, *ys] == roots && *flag == expected,
        _ => false,
    };
    if !shape_matches || provider.source_unit() != source {
        return Err(missing());
    }
    let readers = receipt
        .reader_loans(typed, item, owner)
        .ok_or_else(missing)?;
    let declared = receipt
        .declarations(typed, item, owner)
        .ok_or_else(missing)?;
    let mut reader_ids = Vec::with_capacity(2);
    for loan in readers {
        reader_ids.push(reader_instance(typed, function_ids, loan, span)?);
    }
    for ty in [BuiltinType::Int, BuiltinType::Boolean] {
        types.intern(
            module,
            typed,
            typed.types().builtin(ty).ok_or_else(missing)?,
            span,
        )?;
    }
    let mut callables = BTreeMap::new();
    let mut thunks = Vec::with_capacity(2);
    for ((expression, body, callable_ty, capture), root) in declared.into_iter().zip(roots) {
        let (callable, thunk) = declare_shared_arm(
            module,
            types,
            typed,
            (item, owner),
            (expression, body, callable_ty, capture),
            root,
            span,
        )?;
        callables.insert(expression, callable);
        thunks.push(thunk);
    }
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
    let references = symbol_references(names, source, Namespace::Value);
    let inputs = NamedRotationInputs {
        sources,
        parsed,
        typed,
        source_unit: source,
        scope,
        span,
        parameters: &plan.parameter_symbols,
        declarations: &declarations,
        references: &references,
        callables: &callables,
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
    for (((id, thunk), reader), loan) in thunks.into_iter().zip(reader_ids).zip(readers) {
        emit_named_rotation_thunk(
            &inputs,
            &types,
            &thunk,
            NamedRotationThunkRole::Reader(reader, loan),
            module.functions.get_mut(id.index()).ok_or_else(missing)?,
        )?;
    }
    crate::ssa::refine::build::emit_direct_shared(
        &inputs,
        &types,
        receipt,
        item,
        owner,
        module
            .functions
            .get_mut(plan.id.index())
            .ok_or_else(missing)?,
    )
}

pub(super) fn reader_instance(
    typed: &CompilationUnitTypes,
    function_ids: &BTreeMap<UnitFunctionInstanceKey, FunctionId>,
    loan: &lang_frontend::ownership_checking::UnitLoanFact,
    span: Span,
) -> Result<FunctionId, LoweringError> {
    let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
    let call = typed.call(loan.call()).ok_or_else(missing)?;
    let UnitCallTarget::Declaration(reader) = call.target() else {
        return Err(missing());
    };
    function_ids
        .get(&UnitFunctionInstanceKey::new(reader, vec![]))
        .copied()
        .ok_or_else(missing)
}

/// Declares one Shared arm from an already authenticated source-owned packet.
/// No source declaration, reader, or program is created here.
pub(super) fn declare_shared_arm(
    module: &mut Module,
    types: &mut UnitTypeLowering,
    typed: &CompilationUnitTypes,
    (item, owner): (UnitItemId, DeclarationId),
    declaration: (
        UnitExpressionId,
        UnitStatementId,
        lang_frontend::type_checking::UnitTypeId,
        UnitClosureCaptureDescriptor,
    ),
    root: UnitSymbolId,
    span: Span,
) -> Result<(RefineCallable, (FunctionId, RefineThunk)), LoweringError> {
    let (expression, body, callable_ty, capture) = declaration;
    let source = item.source_unit();
    let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
    if capture.lambda() != expression
        || capture.source() != UnitClosureCaptureSource::Symbol(root)
        || capture.mode() != ClosureCaptureMode::Shared
        || capture.effect() != ClosureCaptureEffect::Borrow
        || capture.borrow_kind() != Some(LoanKind::Shared)
        || typed.expression_type(expression) != Some(callable_ty)
    {
        return Err(missing());
    }
    let at = capture.reference_span();
    let ty = types.intern(module, typed, capture.ty(), at)?;
    let storage = capture_layout::shared_capture_storage(module, ty, at)?;
    let identity = format!(
        "unit.direct.s{}.d{}.e{}",
        source.index(),
        owner.index(),
        expression.expression().index()
    );
    let (callable, environment, params) = declaration::environment(
        module,
        &identity,
        CallableSignature {
            parameters: vec![],
            returns: vec![],
            never_returns: false,
        },
        vec![],
        vec![storage],
        vec![ClosureCaptureType {
            mode: SsaCaptureMode::Shared,
            ty,
        }],
        at,
    )?;
    let thunk = declaration::thunk(module, &identity, callable, vec![], params, at)?;
    Ok((
        RefineCallable {
            callable,
            thunk,
            captures: vec![RefineCapture {
                symbol: root,
                unit_ty: capture.ty(),
                ty,
                mode: capture.mode(),
                borrow_kind: capture.borrow_kind(),
                effect: capture.effect(),
                checked_callable_layout: false,
                captured_view: None,
            }],
        },
        (
            thunk,
            RefineThunk {
                mbc02_field: None,
                direct_capture_call: None,
                enclosing: None,
                expression,
                body: body.statement(),
                result: None,
                environment: Some(environment),
                captures: vec![RefineThunkCapture {
                    symbol: root,
                    ty: capture.ty(),
                    target: ty,
                    captured_view: false,
                    storage,
                    callable_view: None,
                    mode: capture.mode(),
                    borrow_kind: capture.borrow_kind(),
                    span: at,
                }],
            },
        ),
    ))
}
