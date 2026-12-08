//! Reachable compilation-unit body 使用的 scalar storage type 预规划。
use lang_frontend::ownership_checking::UnitLoweringFacts;

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{
        NameResolution, ScopeId, ScopeKind, SymbolKind, ValidatedCompilationUnitNames,
    },
    parser::{
        AssignmentOperator, BinaryOperator, Expression, Item, LiteralKind, NameMarker, ParsedFile,
        PrefixOperator, Statement, WhenCondition,
    },
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypes, IntegerOperationKind, IntrinsicTypeConstructor,
        UnitCallTarget, UnitConstructionTarget, UnitExpressionId, UnitTypeId, UnitTypeKind,
        UnitTypeRefId,
    },
};

use super::{
    super::{LoweringError, LoweringErrorKind, unit_plan::resolve_concrete_type},
    builtin_type, lowering_error,
    scalar::is_integer_builtin,
    span_contains,
    type_lower::{UnitTypeLowering, is_inline_nullable_inner, is_supported_storage_type},
};
use crate::ssa::{
    lowering_support::nullable_heap_owner_payload, model::Module, unit_plan::UnitPlannedInstance,
};

/// 在签名与函数体之前冻结 reachable Map 查询结果的 identity。
pub(in crate::ssa) fn intern_map_result_types(
    module: &mut Module,
    parsed_by_source: &[&ParsedFile],
    instances: &[UnitPlannedInstance],
    typed: &CompilationUnitTypes,
    types: &mut UnitTypeLowering,
) -> Result<(), LoweringError> {
    for instance in instances {
        let parsed = parsed_by_source
            .get(instance.source_unit().index())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, instance.span()))?;
        let descriptors = typed
            .map_gets()
            .iter()
            .map(|get| (get.expression(), get.value_type(), get.result_type()))
            .chain(typed.map_removes().iter().map(|remove| {
                (
                    remove.expression(),
                    remove.value_type(),
                    remove.result_type(),
                )
            }));
        for (expression, value_type, result_type) in descriptors {
            if expression.source_unit() != instance.source_unit() {
                continue;
            }
            let span = parsed
                .ast()
                .expressions()
                .get(expression.expression())
                .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, instance.span()))?
                .span();
            if !span_contains(instance.span(), span) {
                continue;
            }
            let value_type = resolve_concrete_type(
                typed,
                value_type,
                instance.substitutions(),
                instance.key().static_self(),
                span,
            )?;
            // Scoped 三态已启用；旧按值查询/owned remove 不将 Found(null) 合并为 Missing。
            if matches!(
                typed.types().get(value_type),
                Some(lang_frontend::type_checking::UnitTypeKind::Nullable(_))
            ) {
                return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
            }
            let result = resolve_concrete_type(
                typed,
                result_type,
                instance.substitutions(),
                instance.key().static_self(),
                span,
            )?;
            types.intern_map_result(module, typed, result, span)?;
        }
    }
    Ok(())
}

/// 只为当前 reachable instance body 中实际出现的已支持 storage type 建立 SSA identity。
pub(in crate::ssa) fn intern_body_scalar_types(
    module: &mut Module,
    parsed: &ParsedFile,
    instance: &UnitPlannedInstance,
    typed: &CompilationUnitTypes,
    types: &mut UnitTypeLowering,
) -> Result<(), LoweringError> {
    let static_callees = static_call_callees(parsed, instance, typed)?;
    intern_map_iteration_types(module, parsed, instance, typed, types)?;
    if typed
        .sequential_iterations()
        .iter()
        .any(|plan| plan.statement().source_unit() == instance.source_unit())
    {
        for builtin in [BuiltinType::Int, BuiltinType::Boolean] {
            let ty = typed
                .types()
                .builtin(builtin)
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, instance.span()))?;
            types.intern(module, typed, ty, instance.span())?;
        }
    }
    for descriptor in typed.sequential_iterations() {
        if descriptor.statement().source_unit() != instance.source_unit() {
            continue;
        }
        if let lang_frontend::type_checking::IterationProvider::NumericRange(endpoint) =
            descriptor.provider()
        {
            let ty = typed
                .types()
                .builtin(endpoint)
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, instance.span()))?;
            types.intern(module, typed, ty, instance.span())?;
        }
    }
    for (&expression, &ty) in typed.expression_types() {
        if expression.source_unit() != instance.source_unit() {
            continue;
        }
        let span = parsed
            .ast()
            .expressions()
            .get(expression.expression())
            .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, instance.span()))?
            .span();
        if !span_contains(instance.span(), span) {
            continue;
        }
        if static_callees.contains(&expression) {
            continue;
        }
        let layout = match typed.types().get(ty) {
            Some(lang_frontend::type_checking::UnitTypeKind::EnumCase { root, .. }) => *root,
            _ => ty,
        };
        let concrete = resolve_concrete_type(
            typed,
            layout,
            instance.substitutions(),
            instance.key().static_self(),
            span,
        )?;
        if typed.range_size(expression).is_some()
            || typed.call(expression).is_some_and(|d| {
                matches!(
                    d.result_source(),
                    lang_frontend::type_checking::CallableResultSource::Carrier(_)
                )
            })
        {
            types.intern(module, typed, concrete, span)?;
        }
        if matches!(typed.types().get(concrete), Some(lang_frontend::type_checking::UnitTypeKind::Nullable(inner))
            if matches!(builtin_type(typed, *inner), Some(BuiltinType::IntRange | BuiltinType::LongRange)))
        {
            // Map query results were registered before body planning. Otherwise the
            // existing nullable mapper reports Unsupported rather than a missing ID.
            types.intern(module, typed, concrete, span)?;
        }
        if typed.map_construction(expression).is_some() {
            // Consume the concrete descriptor even for unsupported storage shapes, so an
            // inline nullable Map is rejected here rather than becoming a missing SSA fact.
            types.intern(module, typed, concrete, span)?;
        }
        if let Some(primitive) = typed.ownership_primitive(expression) {
            let value_type = resolve_concrete_type(
                typed,
                primitive.value_type(),
                instance.substitutions(),
                instance.key().static_self(),
                span,
            )?;
            if builtin_type(typed, value_type) == Some(BuiltinType::Unit) {
                types.intern(module, typed, value_type, span)?;
            }
        }
        if typed
            .container_construction(expression)
            .is_some_and(|descriptor| {
                descriptor.kind()
                    == lang_frontend::type_checking::ContainerConstructionKind::RuntimeLength
            })
            || requires_enum_discriminant(parsed, typed, expression)?
        {
            for builtin in [BuiltinType::Int, BuiltinType::Boolean] {
                let ty = typed
                    .types()
                    .builtin(builtin)
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
                types.intern(module, typed, ty, span)?;
            }
        }
        let integer_operation = typed
            .integer_operation(expression)
            .map(|operation| operation.kind());
        if integer_operation == Some(IntegerOperationKind::ConvertOrNull) {
            types.intern(module, typed, concrete, span)?;
        }
        if matches!(
            integer_operation,
            Some(IntegerOperationKind::CheckedConvert | IntegerOperationKind::ConvertOrNull)
        ) || checked_operand_type(parsed, instance, typed, expression, concrete)?
            .and_then(|ty| builtin_type(typed, ty))
            .is_some_and(is_integer_builtin)
        {
            let boolean = typed
                .types()
                .builtin(BuiltinType::Boolean)
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
            types.intern(module, typed, boolean, span)?;
        }
        // Joined inline results may have no signature or local to register their layout.
        let inline_join = matches!(typed.types().get(concrete),
            Some(lang_frontend::type_checking::UnitTypeKind::Nullable(inner))
                if matches!(builtin_type(typed, *inner), Some(BuiltinType::String | BuiltinType::Char)));
        if builtin_type(typed, concrete) != Some(BuiltinType::Unit)
            && (is_supported_storage_type(typed, concrete) || inline_join)
        {
            types.intern(module, typed, concrete, span)?;
        }
    }
    Ok(())
}

/// Register the cursor/guard explicitly, then recheck each concrete Map against Module storage.
fn intern_map_iteration_types(
    module: &mut Module,
    parsed: &ParsedFile,
    instance: &UnitPlannedInstance,
    typed: &CompilationUnitTypes,
    types: &mut UnitTypeLowering,
) -> Result<(), LoweringError> {
    for descriptor in typed.map_iterations() {
        if descriptor.statement().source_unit() != instance.source_unit() {
            continue;
        }
        let span = parsed
            .ast()
            .statements()
            .get(descriptor.statement().statement())
            .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, instance.span()))?
            .span();
        if !span_contains(instance.span(), span) {
            continue;
        }
        for builtin in [BuiltinType::ULong, BuiltinType::Boolean] {
            let ty = typed
                .types()
                .builtin(builtin)
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
            types.intern(module, typed, ty, span)?;
        }
        let mut mapped = Vec::new();
        for ty in [
            descriptor.source_type(),
            descriptor.key_type(),
            descriptor.value_type(),
        ] {
            let concrete = resolve_concrete_type(
                typed,
                ty,
                instance.substitutions(),
                instance.key().static_self(),
                span,
            )?;
            mapped.push(types.intern(module, typed, concrete, span)?);
        }
        let kind = match descriptor.kind() {
            lang_frontend::type_checking::MapIterationKind::Map => {
                crate::ssa::model::MapContainerKind::Map
            }
            lang_frontend::type_checking::MapIterationKind::MutableMap => {
                crate::ssa::model::MapContainerKind::MutableMap
            }
        };
        if module.map_container(mapped[0]) != Some((kind, mapped[1], mapped[2])) {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
    }
    Ok(())
}

/// Plan the declared nullable storage of normally formed locals.
/// The complete unit planner has already checked Resource/deinit eligibility.
pub(in crate::ssa) fn intern_formed_nullable_local_types(
    module: &mut Module,
    parsed: &ParsedFile,
    plan: &super::FunctionPlan,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    types: &mut UnitTypeLowering,
) -> Result<(), LoweringError> {
    if plan.instance.key().deinit_owner().is_some() {
        return Ok(());
    }
    let instance = &plan.instance;
    let (_, item, function_span) = super::unwrap_modified(parsed, plan.function_item)?;
    if !matches!(item, Item::Function { .. }) {
        return Err(lowering_error(
            LoweringErrorKind::MissingFact,
            function_span,
        ));
    }
    let source = names
        .names()
        .source_units()
        .get(instance.source_unit().index())
        .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, function_span))?;
    let resolution = source.resolution();
    if source.source_unit() != instance.source_unit()
        || resolution.source_id() != parsed.source_id()
    {
        return Err(lowering_error(
            LoweringErrorKind::MissingFact,
            function_span,
        ));
    }
    for &id in owned.formed_owned_locals() {
        if id.source_unit() != instance.source_unit() {
            continue;
        }
        let symbol = resolution
            .symbols()
            .get(id.symbol().index())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, function_span))?;
        let span = symbol.span();
        if symbol.id() != id.symbol()
            || symbol.kind() != SymbolKind::Variable
            || symbol.is_synthetic()
            || symbol.name() == "_"
            || span.source_id() != parsed.source_id()
        {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        if !formed_in_function(resolution, symbol.scope(), function_span)? {
            continue;
        }
        let declared = typed
            .symbol_type(id)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let Some(UnitTypeKind::Nullable(inner)) = typed.types().get(declared) else {
            continue;
        };
        let map = matches!(
            typed.types().get(*inner),
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap,
                ..
            })
        );
        let concrete_inner = match typed.types().get(*inner) {
            Some(UnitTypeKind::TypeParameter(parameter)) => {
                instance.substitutions().get(parameter).copied()
            }
            Some(UnitTypeKind::StaticSelf(_)) => instance.key().static_self(),
            _ => Some(*inner),
        };
        let inline = concrete_inner.is_some_and(|inner| is_inline_nullable_inner(typed, inner));
        let heap = concrete_inner.is_some_and(|inner| nullable_heap_owner_payload(typed, inner));
        if !map && !inline && !heap {
            continue;
        }
        let declared = resolve_concrete_type(
            typed,
            declared,
            instance.substitutions(),
            instance.key().static_self(),
            span,
        )?;
        // The declared type may be absent from expression facts when only a non-null arm returns.
        types.intern(module, typed, declared, span)?;
    }
    Ok(())
}

/// Consume only a declared lambda's own normally formed nullable Map locals.
pub(in crate::ssa) fn intern_lambda_formed_nullable_map_types(
    module: &mut Module,
    parsed: &ParsedFile,
    plan: &super::closure::CallablePlan,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    types: &mut UnitTypeLowering,
) -> Result<(), LoweringError> {
    let source = names
        .names()
        .source_units()
        .get(plan.source_unit.index())
        .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, plan.span))?;
    let resolution = source.resolution();
    let lambda = parsed
        .ast()
        .expressions()
        .get(plan.expression.expression())
        .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, plan.span))?;
    if source.source_unit() != plan.source_unit
        || plan.expression.source_unit() != plan.source_unit
        || resolution.source_id() != parsed.source_id()
        || lambda.span() != plan.span
        || !matches!(lambda.payload(), Expression::Lambda { body, .. } if *body == plan.body)
    {
        return Err(lowering_error(LoweringErrorKind::MissingFact, plan.span));
    }
    for &id in owned.formed_owned_locals() {
        if id.source_unit() != plan.source_unit {
            continue;
        }
        let symbol = resolution
            .symbols()
            .get(id.symbol().index())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, plan.span))?;
        let span = symbol.span();
        if symbol.id() != id.symbol()
            || symbol.kind() != SymbolKind::Variable
            || symbol.is_synthetic()
            || symbol.name() == "_"
            || span.source_id() != parsed.source_id()
        {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        if !formed_in_lambda(resolution, symbol.scope(), plan.span)? {
            continue;
        }
        let declared = typed
            .symbol_type(id)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        let Some(UnitTypeKind::Nullable(inner)) = typed.types().get(declared) else {
            continue;
        };
        if !matches!(
            typed.types().get(*inner),
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap,
                ..
            })
        ) {
            continue;
        }
        let (initializer, origin) = formed_local_initializer(parsed, span)?;
        let initializer = UnitExpressionId::new(plan.source_unit, initializer);
        if !span_contains(plan.span, origin)
            || typed
                .expression_type(initializer)
                .and_then(|ty| typed.types().get(ty))
                .is_none()
        {
            return Err(lowering_error(LoweringErrorKind::MissingFact, origin));
        }
        let declared = resolve_concrete_type(
            typed,
            declared,
            &plan.substitutions,
            plan.static_self,
            origin,
        )?;
        // The full mapper retains the K/V gate, even when the type is already cached.
        types.intern(module, typed, declared, origin)?;
    }
    Ok(())
}

fn formed_local_initializer(
    parsed: &ParsedFile,
    name_span: Span,
) -> Result<(ExpressionId, Span), LoweringError> {
    let mut found = None;
    for (_, node) in parsed.ast().statements().iter() {
        let Statement::LocalVariable { declaration } = node.payload() else {
            continue;
        };
        let item = parsed
            .ast()
            .items()
            .get(*declaration)
            .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, name_span))?;
        if let Item::Variable {
            name: NameMarker::Present(name),
            initializer,
            ..
        } = item.payload()
            && *name == name_span
            && found.replace(*initializer).is_some()
        {
            return Err(lowering_error(LoweringErrorKind::MissingFact, name_span));
        }
    }
    let initializer =
        found.ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, name_span))?;
    let origin = parsed
        .ast()
        .expressions()
        .get(initializer)
        .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, name_span))?
        .span();
    if origin.source_id() != parsed.source_id() {
        return Err(lowering_error(LoweringErrorKind::MissingFact, name_span));
    }
    Ok((initializer, origin))
}

pub(in crate::ssa) fn formed_in_lambda(
    names: &NameResolution,
    mut id: ScopeId,
    lambda_span: Span,
) -> Result<bool, LoweringError> {
    for _ in 0..names.scopes().len() {
        let scope = names
            .scopes()
            .get(id.index())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, lambda_span))?;
        match scope.kind() {
            ScopeKind::Lambda => return Ok(scope.span() == Some(lambda_span)),
            ScopeKind::Function
            | ScopeKind::File
            | ScopeKind::Classifier
            | ScopeKind::Companion => {
                return Ok(false);
            }
            _ => {
                id = scope
                    .parent()
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, lambda_span))?;
            }
        }
    }
    Err(lowering_error(LoweringErrorKind::MissingFact, lambda_span))
}

pub(in crate::ssa) fn formed_in_function(
    names: &NameResolution,
    mut id: ScopeId,
    function_span: Span,
) -> Result<bool, LoweringError> {
    for _ in 0..names.scopes().len() {
        let scope = names
            .scopes()
            .get(id.index())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, function_span))?;
        match scope.kind() {
            ScopeKind::Function => return Ok(scope.span() == Some(function_span)),
            ScopeKind::Lambda | ScopeKind::File | ScopeKind::Classifier | ScopeKind::Companion => {
                return Ok(false);
            }
            _ => {
                id = scope
                    .parent()
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, function_span))?;
            }
        }
    }
    Err(lowering_error(
        LoweringErrorKind::MissingFact,
        function_span,
    ))
}

/// Direct declaration calls lower their selected instance, never the callee's template Function value.
fn static_call_callees(
    parsed: &ParsedFile,
    instance: &UnitPlannedInstance,
    typed: &CompilationUnitTypes,
) -> Result<BTreeSet<UnitExpressionId>, LoweringError> {
    let mut callees = BTreeSet::new();
    for call in typed.calls() {
        let expression = call.expression();
        if expression.source_unit() != instance.source_unit() {
            continue;
        }
        let UnitCallTarget::Declaration(target) = call.target() else {
            continue;
        };
        if typed
            .signatures()
            .declaration(target)
            .and_then(|signature| signature.callable())
            .is_none()
        {
            continue;
        }
        let node = parsed
            .ast()
            .expressions()
            .get(expression.expression())
            .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, instance.span()))?;
        if !span_contains(instance.span(), node.span()) {
            continue;
        }
        let Expression::Call { callee, .. } = node.payload() else {
            return Err(lowering_error(LoweringErrorKind::MissingFact, node.span()));
        };
        mark_static_callee_chain(parsed, expression, *callee, &mut callees)?;
    }
    Ok(callees)
}

/// Parentheses preserve the descriptor-selected static role; arguments and receivers keep their types.
fn mark_static_callee_chain(
    parsed: &ParsedFile,
    call: UnitExpressionId,
    mut callee: lang_frontend::ast::ExpressionId,
    callees: &mut BTreeSet<UnitExpressionId>,
) -> Result<(), LoweringError> {
    loop {
        let node = parsed
            .ast()
            .expressions()
            .get(callee)
            .map_err(|_| LoweringError {
                kind: LoweringErrorKind::MissingFact,
                span: None,
            })?;
        callees.insert(UnitExpressionId::new(call.source_unit(), callee));
        let Expression::Group { expression } = node.payload() else {
            return Ok(());
        };
        callee = *expression;
    }
}

fn requires_enum_discriminant(
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    expression: UnitExpressionId,
) -> Result<bool, LoweringError> {
    let node = parsed
        .ast()
        .expressions()
        .get(expression.expression())
        .map_err(|_| LoweringError {
            kind: LoweringErrorKind::MissingFact,
            span: None,
        })?;
    if let Expression::TypeTest { type_ref, .. } = node.payload() {
        return Ok(typed
            .type_ref_type(UnitTypeRefId::new(expression.source_unit(), *type_ref))
            .and_then(|ty| typed.types().get(ty))
            .is_some_and(|kind| matches!(kind, UnitTypeKind::EnumCase { .. })));
    }
    Ok(matches!(
        node.payload(),
        Expression::When { entries, .. }
            if entries.iter().flat_map(|entry| &entry.conditions).any(|condition| {
                match condition {
                    WhenCondition::TypeTest { .. } => true,
                    // Enum expression cases use Int tags and Boolean comparisons,
                    // regardless of the when expression's own result type.
                    WhenCondition::Expression(case) => typed
                        .construction(UnitExpressionId::new(expression.source_unit(), *case))
                        .is_some_and(|descriptor| {
                            matches!(descriptor.target(), UnitConstructionTarget::EnumCase(_))
                        }),
                    _ => false,
                }
            })
    ))
}

fn checked_operand_type(
    parsed: &ParsedFile,
    instance: &UnitPlannedInstance,
    typed: &CompilationUnitTypes,
    expression: UnitExpressionId,
    expression_type: UnitTypeId,
) -> Result<Option<UnitTypeId>, LoweringError> {
    let node = parsed
        .ast()
        .expressions()
        .get(expression.expression())
        .map_err(|_| LoweringError {
            kind: LoweringErrorKind::MissingFact,
            span: None,
        })?;
    let checked = match node.payload() {
        Expression::Binary {
            operator:
                BinaryOperator::Add
                | BinaryOperator::Subtract
                | BinaryOperator::Multiply
                | BinaryOperator::Divide
                | BinaryOperator::Remainder,
            ..
        } => Some(expression_type),
        Expression::Prefix {
            operator: PrefixOperator::Minus,
            operand,
            ..
        } => {
            let operand = parsed
                .ast()
                .expressions()
                .get(*operand)
                .map_err(|_| LoweringError {
                    kind: LoweringErrorKind::MissingFact,
                    span: None,
                })?;
            (!matches!(
                operand.payload(),
                Expression::Literal(LiteralKind::Integer(_))
            ))
            .then_some(expression_type)
        }
        Expression::Assignment {
            target, operator, ..
        } if *operator != AssignmentOperator::Assign => {
            let target = typed
                .expression_type(UnitExpressionId::new(expression.source_unit(), *target))
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, node.span()))?;
            Some(resolve_concrete_type(
                typed,
                target,
                instance.substitutions(),
                instance.key().static_self(),
                node.span(),
            )?)
        }
        _ => None,
    };
    Ok(checked)
}

/// One physical parameter of a source-authorized private worker. Never registers the source
/// function type in UnitTypeLowering, where aggregate/return/borrow uses look it up.
#[allow(clippy::too_many_arguments)]
pub(super) fn scoped_owned_parameter(
    module: &mut Module,
    typed: &CompilationUnitTypes,
    receipt: &crate::ssa::unit_plan::scoped_owned::Worker,
    symbol: lang_frontend::name_resolution::UnitSymbolId,
    concrete: UnitTypeId,
    mode: lang_frontend::type_checking::ParameterMode,
    previous: &[crate::ssa::model::EntityType],
    span: Span,
) -> Result<crate::ssa::model::SsaTypeId, LoweringError> {
    use crate::ssa::model::{EntityType, SsaTypeKind};
    let prefix_matches = if receipt.rhs.is_some() {
        matches!(previous, [EntityType::Value(list)] if matches!(
            module.type_kind(*list), Some(SsaTypeKind::SequentialContainer {
                kind: crate::ssa::model::SequentialContainerKind::List, element
            }) if module.type_kind(*element) == Some(&SsaTypeKind::Integer { bits: 32, signed: true })
        ))
    } else {
        previous.iter().all(|slot| {
            matches!(slot, EntityType::Value(ty)
                if module.type_kind(*ty) == Some(&SsaTypeKind::ScopedOwningCallable))
        })
    };
    if !prefix_matches
        || receipt
            .at_argument(previous.len())
            .is_none_or(|formal| formal.formal != symbol)
        || mode != lang_frontend::type_checking::ParameterMode::Value
        || typed.symbol_type(symbol) != Some(concrete)
        || !matches!(typed.types().get(concrete), Some(UnitTypeKind::Function {
            move_only: true, parameters, return_type
        }) if parameters.is_empty() && builtin_type(typed, *return_type) == Some(BuiltinType::Unit))
    {
        return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
    }
    Ok(module.intern_type(SsaTypeKind::ScopedOwningCallable))
}

#[cfg(test)]
mod tests {
    use lang_frontend::{
        name_resolution::{SourceUnitInput, index_compilation_unit},
        source::SourceMap,
        type_checking::{UnitCallableTarget, UnitTypeKind, standard_environments},
    };

    use super::*;
    use crate::ssa::{
        model::{Program, SsaTypeKind},
        unit_lower_test_support::{analyze, declaration, parsed},
        unit_plan::plan_unit_instances,
    };

    #[test]
    fn generic_body_type_plan_resolves_the_concrete_instance_type() {
        let mut sources = SourceMap::new();
        let (provider_source, provider) = parsed(
            &mut sources,
            "p/provider.ko",
            "package p\n\
             fun <T> keep(own input: T): Unit {\n\
                 val kept = input\n\
             }",
        );
        let (consumer_source, consumer) = parsed(
            &mut sources,
            "q/consumer.ko",
            "package q\nfun entry(): Unit { val done = p.keep(\"generic\") }",
        );
        let inputs = [
            SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
            SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
        ];
        let (name_environment, type_environment) = standard_environments();
        let (names, typed, owned) =
            analyze(&sources, &inputs, &name_environment, &type_environment);
        let instances = plan_unit_instances(
            &sources,
            &inputs,
            &names,
            &type_environment,
            &typed,
            &owned,
            declaration(&names, "q", "entry"),
        )
        .expect("generic unit instance plan succeeds");
        let keep = instances
            .iter()
            .find(|instance| !instance.key().type_arguments().is_empty())
            .expect("concrete generic keep instance exists");

        let mut program = Program::default();
        let module_id = program.add_module("type-plan-test");
        let module = program
            .module_mut(module_id)
            .expect("new test module exists");
        let mut types = UnitTypeLowering::new(&names);
        intern_body_scalar_types(module, &provider, keep, typed.types(), &mut types)
            .expect("direct T body fact resolves through the String substitution");

        assert_eq!(module.types, vec![SsaTypeKind::StringOwner]);
        assert_eq!(types.type_ids().len(), 1);
    }

    #[test]
    fn scalar_type_plan_keeps_static_callees_and_generic_function_values_out_of_storage() {
        let mut sources = SourceMap::new();
        let (provider_source, provider) = parsed(
            &mut sources,
            "p/provider.ko",
            "package p\n\
             fun <T> inner(own input: T): Unit {}\n\
             fun <T> relay(own input: T): Unit { inner(input) }\n\
             fun <T> functionValue(own input: T): Unit {\n\
                 val action: (borrow T) -> Unit = { value -> }\n\
                 action(input)\n\
             }",
        );
        let (consumer_source, consumer) = parsed(
            &mut sources,
            "q/consumer.ko",
            "package q\nfun entry(): Unit { p.relay(\"generic\"); p.functionValue(1) }",
        );
        let inputs = [
            SourceUnitInput::new("root", "p/provider.ko", provider_source, &provider),
            SourceUnitInput::new("root", "q/consumer.ko", consumer_source, &consumer),
        ];
        let (name_environment, type_environment) = standard_environments();
        let (names, typed, owned) =
            analyze(&sources, &inputs, &name_environment, &type_environment);
        let instances = plan_unit_instances(
            &sources,
            &inputs,
            &names,
            &type_environment,
            &typed,
            &owned,
            declaration(&names, "q", "entry"),
        )
        .expect("both source-selected generic instances are planned");
        for (name, direct) in [("relay", true), ("functionValue", false)] {
            let target = UnitCallableTarget::Declaration(declaration(&names, "p", name));
            let instance = instances
                .iter()
                .find(|instance| instance.key().target() == target)
                .unwrap();
            let excluded = static_call_callees(&provider, instance, typed.types()).unwrap();
            assert_eq!(excluded.len(), usize::from(direct));
            if direct {
                let callee = *excluded.first().unwrap();
                assert!(matches!(
                    typed
                        .types()
                        .expression_type(callee)
                        .and_then(|ty| typed.types().types().get(ty)),
                    Some(UnitTypeKind::Function { .. })
                ));
                let concrete = resolve_concrete_type(
                    typed.types(),
                    typed.types().expression_type(callee).unwrap(),
                    instance.substitutions(),
                    None,
                    instance.span(),
                )
                .expect("the frontend has published the source-selected concrete Function type");
                let Some(UnitTypeKind::Function { parameters, .. }) =
                    typed.types().types().get(concrete)
                else {
                    panic!("the concrete static callee still has a Function type");
                };
                assert_eq!(parameters.len(), 1);
                assert_eq!(
                    builtin_type(typed.types(), parameters[0].ty()),
                    Some(BuiltinType::String)
                );
            } else {
                assert!(typed.types().calls().iter().any(|call| {
                    call.target() == UnitCallTarget::FunctionValue
                        && call.expression().source_unit() == instance.source_unit()
                }));
            }
            let mut program = Program::default();
            let module_id = program.add_module("callee-role-test");
            let module = program.module_mut(module_id).unwrap();
            let mut types = UnitTypeLowering::new(&names);
            let result =
                intern_body_scalar_types(module, &provider, instance, typed.types(), &mut types);
            if direct {
                result.expect("direct calls do not materialize their template callee as a value");
                assert_eq!(module.types, vec![SsaTypeKind::StringOwner]);
            } else {
                result.expect("canonical Function queries do not grant scalar storage");
            }
            assert!(
                !module.types.iter().any(|ty| matches!(
                    ty,
                    SsaTypeKind::FunctionPointer { .. } | SsaTypeKind::ConcreteClosure { .. }
                )),
                "concrete callable ABI must come from sealed provenance, not this scalar planner"
            );
        }
    }

    #[test]
    fn static_callee_chain_marks_groups_but_keeps_call_arguments() {
        let mut sources = SourceMap::new();
        let (source, file) = parsed(
            &mut sources,
            "groups.ko",
            "fun target(value: Int): Unit {}\nfun entry(): Unit { ((target))(1) }",
        );
        let (call_id, call) = file
            .ast()
            .expressions()
            .iter()
            .find(|(_, node)| matches!(node.payload(), Expression::Call { .. }))
            .unwrap();
        let Expression::Call {
            callee, arguments, ..
        } = call.payload()
        else {
            unreachable!();
        };
        let inputs = [SourceUnitInput::new("root", "groups.ko", source, &file)];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let source_unit = index.source_units()[0].id();
        let call_id = UnitExpressionId::new(source_unit, call_id);
        let mut excluded = BTreeSet::new();
        // This private AST-chain test starts after the descriptor's static-role gate.
        mark_static_callee_chain(&file, call_id, *callee, &mut excluded).unwrap();
        assert_eq!(excluded.len(), 3, "two groups and the selected name");
        assert!(!excluded.contains(&call_id));
        assert!(!excluded.contains(&UnitExpressionId::new(source_unit, arguments[0].value)));
    }
}
