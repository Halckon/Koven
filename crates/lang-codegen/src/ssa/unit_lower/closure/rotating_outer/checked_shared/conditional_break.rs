//! Scoped conditional Break consumes normal planned declarations and reader instances.
use super::*;
use crate::ssa::{
    model::CallableSignature,
    refine::{
        NamedRotationInputs, NamedRotationThunkRole, RefineCallable, RefineThunk, RefineTypes,
        emit_conditional_break, emit_named_rotation_thunk,
    },
    unit_lower::{
        FunctionPlan, FunctionPlanBody, closure::declaration, planned_body::PlannedBodyContext,
        symbol_references, type_lower::UnitTypeLowering,
    },
};
use lang_frontend::{
    name_resolution::Namespace,
    ownership_checking::UnitLoanTarget,
    parser::{Expression, Statement},
};
use std::collections::BTreeMap;

pub(in crate::ssa::unit_lower) fn lower(
    context: &PlannedBodyContext<'_>,
    module: &mut Module,
    types: &mut UnitTypeLowering,
    plan: FunctionPlan,
    checked: &lang_frontend::ownership_checking::ConditionalBreakInputs<'_>,
) -> Result<(), LoweringError> {
    let sources = context.sources;
    let parsed = context.parsed_by_source[plan.instance.source_unit().index()];
    let names = context.names;
    let typed = context.typed;
    let source_plan = context.source_plan;
    let function_ids = context.function_ids;
    let at = plan.instance.span();
    let missing = || lowering_error(LoweringErrorKind::MissingFact, at);
    let invalid = || lowering_error(LoweringErrorKind::InvalidModel, at);
    let source = plan.instance.source_unit();
    let jump = checked.jump();
    let item = UnitItemId::new(source, plan.function_item);
    let UnitCallableTarget::Declaration(owner) = plan.instance.key().target() else {
        return Err(missing());
    };
    let FunctionPlanBody::Block(scope) = plan.body else {
        return Err(missing());
    };
    let declared = names
        .names()
        .index()
        .declarations()
        .get(owner.index())
        .ok_or_else(missing)?;
    if declared.id() != owner
        || declared.source_unit() != source
        || declared.root() != item.item()
        || jump.source_unit() != source
        || source_plan.source(plan.instance.source_token()) != Some(plan.instance.key())
        || plan.receiver.is_some()
        || plan.inout_parameter.is_some()
        || plan.instance.owner().is_some()
        || !plan.instance.substitutions().is_empty()
        || !plan.instance.key().type_arguments().is_empty()
    {
        return Err(missing());
    }
    let [xs, ys, flags] = plan.parameter_symbols.as_slice() else {
        return Err(missing());
    };
    let (thin, _, roots, _, _) = checked.source_slots();
    if roots != [*xs, *ys]
        || !matches!(checked.provider().source(), Some(UnitLoanTarget::Place(place))
        if place.is_root() && place.root() == *flags)
    {
        return Err(missing());
    }
    let [left, right] = [
        checked.taken(0).ok_or_else(missing)?,
        checked.taken(1).ok_or_else(missing)?,
    ];
    if left.reader().0 != right.reader().0 {
        return Err(missing());
    }
    for builtin in [BuiltinType::Int, BuiltinType::Boolean] {
        types.intern(
            module,
            typed,
            typed.types().builtin(builtin).ok_or_else(missing)?,
            at,
        )?;
    }
    let ast = parsed.ast();
    let identity = format!("unit.break.s{}.d{}.thin", source.index(), owner.index());
    let sig = || CallableSignature {
        parameters: vec![],
        returns: vec![],
        never_returns: false,
    };
    let Expression::Lambda {
        body: thin_body, ..
    } = ast
        .expressions()
        .get(thin.expression())
        .map_err(|_| missing())?
        .payload()
    else {
        return Err(missing());
    };
    if !matches!(ast.statements().get(*thin_body).map_err(|_| missing())?.payload(),
        Statement::LambdaBody { elements } if elements.is_empty())
    {
        return Err(missing());
    }
    let (thin_ty, environment, thin_params) =
        declaration::lambda_abi(module, &identity, sig(), vec![], vec![], vec![], at)?;
    let thin_id = declaration::thunk(module, &identity, thin_ty, vec![], thin_params, at)?;
    let mut callables = BTreeMap::from([(
        thin,
        RefineCallable {
            callable: thin_ty,
            thunk: thin_id,
            captures: vec![],
        },
    )]);
    let mut thunks = vec![(
        thin_id,
        RefineThunk {
            mbc02_field: None,
            direct_capture_call: None,
            enclosing: None,
            expression: thin,
            body: *thin_body,
            result: None,
            environment,
            captures: vec![],
        },
        NamedRotationThunkRole::Thin,
    )];
    for (arm, root) in [&left, &right].into_iter().zip(roots) {
        let (capture, body, callable_ty) = arm.callable();
        let (reader, loan) = arm.reader();
        if !matches!(typed.call(loan.call()).map(|call| call.target()),
            Some(UnitCallTarget::Declaration(actual)) if actual == reader)
        {
            return Err(missing());
        }
        let reader = super::direct::reader_instance(typed, function_ids, loan, at)?;
        let (callable, (id, thunk)) = super::direct::declare_shared_arm(
            module,
            types,
            typed,
            (item, owner),
            (capture.lambda(), body, callable_ty, capture),
            root,
            at,
        )?;
        if callables.insert(capture.lambda(), callable).is_some() {
            return Err(missing());
        }
        thunks.push((id, thunk, NamedRotationThunkRole::Reader(reader, loan)));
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
        span: at,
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
    for (id, thunk, role) in thunks {
        emit_named_rotation_thunk(
            &inputs,
            &types,
            &thunk,
            role,
            module.functions.get_mut(id.index()).ok_or_else(invalid)?,
        )?;
    }
    emit_conditional_break(
        &inputs,
        &types,
        checked,
        jump,
        module
            .functions
            .get_mut(plan.id.index())
            .ok_or_else(invalid)?,
    )
}
