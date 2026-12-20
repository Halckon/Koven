use super::*;
use crate::ssa::{
    unit_lower::{
        FunctionPlan, FunctionPlanBody, planned_body::PlannedBodyContext,
        type_lower::UnitTypeLowering,
    },
    unit_plan::UnitFunctionInstanceKey,
};
use lang_frontend::name_resolution::Namespace;

/// Lower only the sealed named scope and its exact four source callables.
pub(in crate::ssa::unit_lower) fn lower(
    context: &PlannedBodyContext<'_>,
    module: &mut Module,
    types: &mut UnitTypeLowering,
    plan: FunctionPlan,
    readiness: lang_frontend::ownership_checking::UnitRotationDeclaration,
) -> Result<(), LoweringError> {
    let sources = context.sources;
    let parsed = context.parsed_by_source[plan.instance.source_unit().index()];
    let names = context.names;
    let typed = context.typed;
    let source_plan = context.source_plan;
    let function_ids = context.function_ids;
    use crate::ssa::refine::{
        self, NamedRotationInputs, NamedRotationThunkRole, RefineCallable, RefineCapture,
        RefineTypes,
    };
    let source = plan.instance.source_unit();
    let span = plan.instance.span();
    let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
    let UnitCallableTarget::Declaration(owner) = plan.instance.key().target() else {
        return Err(missing());
    };
    let item = UnitItemId::new(source, plan.function_item);
    let FunctionPlanBody::Block(root) = plan.body else {
        return Err(missing());
    };
    let lang_frontend::parser::Statement::Block { elements } = parsed
        .ast()
        .statements()
        .get(root)
        .map_err(|_| missing())?
        .payload()
    else {
        return Err(missing());
    };
    let [_, _, _, first, _, _, _] = elements.as_slice() else {
        return Err(missing());
    };
    let parameters: [UnitSymbolId; 2] = plan
        .parameter_symbols
        .as_slice()
        .try_into()
        .map_err(|_| missing())?;
    if plan.receiver.is_some() || plan.inout_parameter.is_some() {
        return Err(missing());
    }
    let declared = declare_checked(
        module,
        parsed,
        typed,
        &plan.instance,
        source_plan,
        types,
        &readiness,
    )?;
    let body = readiness
        .into_body(typed, owner, item, UnitStatementId::new(source, *first))
        .ok_or_else(missing)?;
    if body.scope().0 != UnitStatementId::new(source, root) {
        return Err(missing());
    }
    let reader_id = function_ids
        .get(&UnitFunctionInstanceKey::new(declared.reader, vec![]))
        .copied()
        .ok_or_else(missing)?;
    let run = plan.id;
    for builtin in [BuiltinType::Int, BuiltinType::Boolean] {
        let ty = typed.types().builtin(builtin).ok_or_else(missing)?;
        types.intern(module, typed, ty, span)?;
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
        .map(|row| {
            let span = row.span();
            (
                (span.start(), span.end()),
                UnitSymbolId::new(source, row.id()),
            )
        })
        .collect();
    let references = crate::ssa::unit_lower::symbol_references(names, source, Namespace::Value);
    let callable = |plan: &super::super::super::CallablePlan| RefineCallable {
        callable: plan.callable,
        thunk: plan.thunk,
        captures: plan
            .captures
            .iter()
            .map(|row| RefineCapture {
                symbol: row.symbol,
                unit_ty: row.unit_ty,
                ty: row.ty,
                checked_callable_layout: row.callable_view.is_some(),
                captured_view: None,
                mode: row.mode,
                borrow_kind: row.borrow_kind,
                effect: row.effect,
            })
            .collect(),
    };
    let callables = declared
        .inner
        .iter()
        .map(|plan| (plan.expression, callable(plan)))
        .collect();
    let variants = declared.abi.thunks.each_ref().map(callable);
    let inputs = NamedRotationInputs {
        sources,
        parsed,
        typed,
        source_unit: source,
        scope: body.scope().0.statement(),
        span,
        parameters: &parameters,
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
    for (plan, role) in declared
        .inner
        .iter()
        .zip([
            NamedRotationThunkRole::Thin,
            NamedRotationThunkRole::Thin,
            NamedRotationThunkRole::Reader(reader_id, body.reader_loan()),
        ])
        .chain(
            declared
                .abi
                .thunks
                .iter()
                .map(|plan| (plan, NamedRotationThunkRole::Wrapper)),
        )
    {
        let refine_thunk = super::super::super::declaration::refine_thunk(plan);
        let function = module
            .functions
            .get_mut(plan.thunk.index())
            .ok_or_else(missing)?;
        refine::emit_named_rotation_thunk(&inputs, &types, &refine_thunk, role, function)?;
    }
    let function = module.functions.get_mut(run.index()).ok_or_else(missing)?;
    refine::emit_named_rotation(&inputs, body, variants.each_ref(), &types, function)
}
