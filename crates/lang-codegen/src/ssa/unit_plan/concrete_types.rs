//! 仅查找 frontend 已发布的 canonical type，保留 preflight 与正式替换的各自边界。

use std::collections::BTreeMap;

use lang_frontend::{
    name_resolution::UnitSymbolId,
    source::Span,
    type_checking::{
        CompilationUnitTypes, IntrinsicTypeConstructor, NominalKind, UnitFunctionParameterType,
        UnitTypeId, UnitTypeKind,
    },
};

use super::lowering_error;
use crate::ssa::{LoweringError, LoweringErrorKind};

/// 只查找 frontend 已发布的 canonical specialization，不创建新的 concrete type。
pub(super) fn specialize_preflight_type(
    typed: &CompilationUnitTypes,
    ty: UnitTypeId,
    static_self: Option<UnitTypeId>,
    substitutions: Option<&BTreeMap<UnitSymbolId, UnitTypeId>>,
) -> Option<UnitTypeId> {
    match typed.types().get(ty)? {
        UnitTypeKind::TypeParameter(parameter) => substitutions
            .and_then(|substitutions| substitutions.get(parameter).copied())
            .or(Some(ty)),
        UnitTypeKind::StaticSelf(_) => static_self,
        UnitTypeKind::Nullable(inner) => {
            let inner = specialize_preflight_type(typed, *inner, static_self, substitutions)?;
            typed.types().find(&UnitTypeKind::Nullable(inner))
        }
        UnitTypeKind::Nominal {
            declaration,
            arguments,
        } => {
            let arguments = arguments
                .iter()
                .map(|&argument| {
                    specialize_preflight_type(typed, argument, static_self, substitutions)
                })
                .collect::<Option<Vec<_>>>()?;
            typed.types().find(&UnitTypeKind::Nominal {
                declaration: *declaration,
                arguments,
            })
        }
        UnitTypeKind::Intrinsic {
            constructor,
            arguments,
        } => {
            let arguments = arguments
                .iter()
                .map(|&argument| {
                    specialize_preflight_type(typed, argument, static_self, substitutions)
                })
                .collect::<Option<Vec<_>>>()?;
            typed.types().find(&UnitTypeKind::Intrinsic {
                constructor: *constructor,
                arguments,
            })
        }
        _ => Some(ty),
    }
}

pub(crate) fn resolve_concrete_type(
    typed: &CompilationUnitTypes,
    ty: UnitTypeId,
    substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
    static_self: Option<UnitTypeId>,
    span: Span,
) -> Result<UnitTypeId, LoweringError> {
    match typed.types().get(ty) {
        Some(UnitTypeKind::TypeParameter(parameter)) => substitutions
            .get(parameter)
            .copied()
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span)),
        Some(UnitTypeKind::StaticSelf(_)) => {
            static_self.ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))
        }
        Some(UnitTypeKind::Function {
            move_only,
            parameters,
            return_type,
        }) => {
            let parameters = parameters
                .iter()
                .map(|parameter| {
                    let ty = resolve_concrete_type(
                        typed,
                        parameter.ty(),
                        substitutions,
                        static_self,
                        span,
                    )?;
                    Ok(UnitFunctionParameterType::new(parameter.mode(), ty))
                })
                .collect::<Result<Vec<_>, LoweringError>>()?;
            let return_type =
                resolve_concrete_type(typed, *return_type, substitutions, static_self, span)?;
            typed
                .types()
                .find(&UnitTypeKind::Function {
                    move_only: *move_only,
                    parameters,
                    return_type,
                })
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))
        }
        Some(UnitTypeKind::Nullable(inner)) => {
            let inner = resolve_concrete_type(typed, *inner, substitutions, static_self, span)?;
            typed
                .types()
                .find(&UnitTypeKind::Nullable(inner))
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))
        }
        Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) => {
            let arguments = arguments
                .iter()
                .map(|&argument| {
                    resolve_direct_type_argument(typed, argument, substitutions, static_self, span)
                })
                .collect::<Result<Vec<_>, _>>()?;
            typed
                .types()
                .find(&UnitTypeKind::Nominal {
                    declaration: *declaration,
                    arguments,
                })
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))
        }
        Some(
            kind @ UnitTypeKind::Intrinsic {
                constructor,
                arguments,
            },
        ) if matches!(
            constructor,
            IntrinsicTypeConstructor::View
                | IntrinsicTypeConstructor::Array
                | IntrinsicTypeConstructor::List
                | IntrinsicTypeConstructor::MutableList
                | IntrinsicTypeConstructor::Map
                | IntrinsicTypeConstructor::MutableMap
        ) && contains_type_parameter(typed, kind) =>
        {
            // Only direct arguments, in declaration order. A Map key and value are
            // independent; neither may authorize substituting a nested template.
            let arity = match constructor {
                IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap => 2,
                _ => 1,
            };
            if arguments.len() != arity {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            }
            let arguments = arguments
                .iter()
                .map(|&argument| {
                    resolve_direct_type_argument(typed, argument, substitutions, static_self, span)
                })
                .collect::<Result<Vec<_>, _>>()?;
            typed
                .types()
                .find(&UnitTypeKind::Intrinsic {
                    constructor: *constructor,
                    arguments,
                })
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))
        }
        Some(kind) if contains_type_parameter(typed, kind) => {
            Err(lowering_error(LoweringErrorKind::UnsupportedNode, span))
        }
        Some(_) => Ok(ty),
        None => Err(lowering_error(LoweringErrorKind::MissingFact, span)),
    }
}

pub(super) fn resolve_direct_type_argument(
    typed: &CompilationUnitTypes,
    ty: UnitTypeId,
    substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
    static_self: Option<UnitTypeId>,
    span: Span,
) -> Result<UnitTypeId, LoweringError> {
    match typed.types().get(ty) {
        Some(UnitTypeKind::TypeParameter(parameter)) => substitutions
            .get(parameter)
            .copied()
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span)),
        Some(UnitTypeKind::StaticSelf(_)) => {
            static_self.ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))
        }
        Some(kind) if contains_type_parameter(typed, kind) => {
            Err(lowering_error(LoweringErrorKind::UnsupportedNode, span))
        }
        Some(_) => Ok(ty),
        None => Err(lowering_error(LoweringErrorKind::MissingFact, span)),
    }
}

/// 只把 exact enum root 的 direct/closed payload 映射为 frontend 已发布的类型。
/// 所有 case 都参与布局；模板 refinement 不成为任一 concrete root 的别名。
pub(crate) fn resolve_enum_runtime_payload_types(
    typed: &CompilationUnitTypes,
    root: UnitTypeId,
    span: Span,
) -> Result<Vec<Vec<UnitTypeId>>, LoweringError> {
    let Some(UnitTypeKind::Nominal {
        declaration,
        arguments,
    }) = typed.types().get(root)
    else {
        return Err(lowering_error(LoweringErrorKind::MissingFact, span));
    };
    let nominal = typed
        .signatures()
        .declaration(*declaration)
        .and_then(|signature| signature.nominal())
        .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
    if nominal.kind() != NominalKind::EnumClass
        || nominal.declaration() != *declaration
        || nominal.type_parameters().len() != arguments.len()
    {
        return Err(lowering_error(LoweringErrorKind::MissingFact, span));
    }
    for &argument in arguments {
        let kind = typed
            .types()
            .get(argument)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        // A valid generic callable template is an unmigrated boundary, not a missing fact.
        if contains_type_parameter(typed, kind) || matches!(kind, UnitTypeKind::StaticSelf(_)) {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
    }
    let substitutions = nominal
        .type_parameters()
        .iter()
        .copied()
        .zip(arguments.iter().copied())
        .collect::<BTreeMap<_, _>>();
    nominal
        .enum_cases()
        .iter()
        .map(|case| {
            if !matches!(typed.types().get(case.case_type()),
            Some(UnitTypeKind::EnumCase { case: symbol, root })
                if *symbol == case.type_symbol() && *root == nominal.ty())
            {
                return Err(lowering_error(
                    LoweringErrorKind::MissingFact,
                    case.name_span(),
                ));
            }
            case.payloads()
                .iter()
                .map(|payload| {
                    resolve_direct_type_argument(
                        typed,
                        payload.ty(),
                        &substitutions,
                        None,
                        payload.span(),
                    )
                })
                .collect()
        })
        .collect()
}

pub(super) fn contains_type_parameter(typed: &CompilationUnitTypes, kind: &UnitTypeKind) -> bool {
    let contains = |ty| {
        typed
            .types()
            .get(ty)
            .is_some_and(|kind| contains_type_parameter(typed, kind))
    };
    match kind {
        UnitTypeKind::TypeParameter(_) => true,
        UnitTypeKind::Nullable(inner) | UnitTypeKind::StaticSelf(inner) => contains(*inner),
        UnitTypeKind::Function {
            parameters,
            return_type,
            ..
        } => parameters.iter().any(|parameter| contains(parameter.ty())) || contains(*return_type),
        UnitTypeKind::Nominal { arguments, .. } | UnitTypeKind::Intrinsic { arguments, .. } => {
            arguments.iter().copied().any(contains)
        }
        UnitTypeKind::EnumCase { root, .. } => contains(*root),
        UnitTypeKind::Builtin(_)
        | UnitTypeKind::Capability(_)
        | UnitTypeKind::IntegerLiteral(_)
        | UnitTypeKind::Deferred(_)
        | UnitTypeKind::Error => false,
    }
}

pub(in crate::ssa::unit_plan) mod deinit {
    //! Hidden resource bodies are reached by runtime storage, never by source calls.

    use super::super::*;
    use lang_frontend::{
        parser::Expression,
        type_checking::{IntrinsicTypeConstructor, ParameterMode},
    };

    pub(in crate::ssa::unit_plan) fn template(
        nominal: &UnitNominalSignature,
        parsed: &ParsedFile,
    ) -> Result<Option<UnitFunctionTemplate>, LoweringError> {
        let Some(descriptor) = nominal.deinit() else {
            return Ok(None);
        };
        let node = parsed
            .ast()
            .items()
            .get(descriptor.item().item())
            .map_err(|_| LoweringError {
                kind: LoweringErrorKind::MissingFact,
                span: None,
            })?;
        if descriptor.owner() != nominal.declaration()
            || descriptor.item().source_unit() != nominal.symbol().source_unit()
            || descriptor.body().source_unit() != descriptor.item().source_unit()
            || descriptor.receiver_type() != nominal.ty()
            || descriptor.receiver_mode() != ParameterMode::Borrow
            || !matches!(node.payload(), Item::Deinit { body, .. } if *body == descriptor.body().statement())
        {
            return Err(lowering_error(LoweringErrorKind::MissingFact, node.span()));
        }
        Ok(Some(UnitFunctionTemplate {
            target: UnitCallableTarget::Declaration(descriptor.owner()),
            source_unit: descriptor.item().source_unit(),
            item: descriptor.item().item(),
            type_parameters: Vec::new(),
            owner: Some(descriptor.owner()),
            span: node.span(),
            deinit: true,
        }))
    }

    /// Direct invocation selects a resource body only through the proved callable origin.
    /// A completed receiver prefix alone cannot admit a lambda whose arguments never dispatch.
    pub(in crate::ssa::unit_plan) fn directly_invoked_lambda(
        owned: &dyn UnitLoweringFacts,
        parsed: &ParsedFile,
        call: &lang_frontend::type_checking::UnitCallDescriptor,
    ) -> Result<Option<UnitExpressionId>, LoweringError> {
        if owned.call_may_dispatch(call.expression()) != Some(true) {
            return Ok(None);
        }
        let node = parsed
            .ast()
            .expressions()
            .get(call.expression().expression())
            .map_err(|_| LoweringError {
                kind: LoweringErrorKind::MissingFact,
                span: None,
            })?;
        let Expression::Call { callee, .. } = node.payload() else {
            return Err(lowering_error(LoweringErrorKind::MissingFact, node.span()));
        };
        let callee = UnitExpressionId::new(call.expression().source_unit(), *callee);
        let Some(fact) = owned.callable_origin(callee) else {
            return Ok(None);
        };
        let lang_frontend::ownership_checking::UnitCallableOrigin::Lambda(lambda) = fact.origin()
        else {
            return Ok(None);
        };
        if lambda.source_unit() != call.expression().source_unit()
            || owned.closure(lambda).is_none()
            || !owned.lambda_was_entered(lambda)
        {
            return Err(lowering_error(LoweringErrorKind::MissingFact, node.span()));
        }
        Ok(Some(lambda))
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::ssa::unit_plan) fn plan_instance_deinits(
        typed: &CompilationUnitTypes,
        owned: &dyn UnitLoweringFacts,
        names: &ValidatedCompilationUnitNames,
        parsed: &ParsedFile,
        template: &UnitFunctionTemplate,
        key: &UnitFunctionInstanceKey,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        resource_lambdas: &BTreeSet<UnitExpressionId>,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
    ) -> Result<(), LoweringError> {
        let mut roots = Vec::new();
        if let Some(owner) = key.deinit_owner() {
            let descriptor = typed
                .signatures()
                .declaration(owner)
                .and_then(|signature| signature.nominal())
                .and_then(|nominal| nominal.deinit())
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, template.span))?;
            roots.push((descriptor.receiver_type(), template.span));
        } else {
            let callable = unit_callable_signature(typed, key.target())
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, template.span))?;
            roots.extend(
                callable
                    .parameters()
                    .iter()
                    .map(|parameter| (parameter.ty(), parameter.span())),
            );
            roots.push((callable.return_type(), template.span));
            if let Some(receiver) = callable.receiver() {
                roots.push((receiver.ty(), receiver.declaration_span()));
            }
        }
        // SPEC-0951：companion 限定名（如泛型 `Box2.of` 的 `Box2`）只是类型名，其模板类型
        // 可含外层类型参数；与 runtime layout 规划一致，不把它当作需析构的值根。
        let companion_shells = super::super::static_calls::static_call_callees_within(
            parsed,
            template.source_unit,
            template.span,
            typed,
            false,
        )?;
        for (&expression, &ty) in typed.expression_types() {
            if expression.source_unit() != template.source_unit
                || companion_shells.contains(&expression)
            {
                continue;
            }
            let span = parsed
                .ast()
                .expressions()
                .get(expression.expression())
                .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, template.span))?
                .span();
            if span_contains(template.span, span) {
                roots.push((ty, span));
            }
        }
        // A nullable/otherwise annotated local can have no expression with its binding type.
        // Consume its published symbol type too, so an unused unsupported resource cannot vanish.
        for (&symbol, &ty) in typed.body_symbol_types() {
            if symbol.source_unit() != template.source_unit {
                continue;
            }
            let span = names.names().source_units()[symbol.source_unit().index()]
                .resolution()
                .symbols()
                .get(symbol.symbol().index())
                .map(|symbol| symbol.span());
            if let Some(span) = span.filter(|&span| span_contains(template.span, span)) {
                roots.push((ty, span));
            }
        }
        let lambda_spans = parsed
            .ast()
            .expressions()
            .iter()
            .filter_map(|(expression, node)| {
                (matches!(node.payload(), Expression::Lambda { .. })
                    && span_contains(template.span, node.span()))
                .then_some((
                    UnitExpressionId::new(template.source_unit, expression),
                    node.span(),
                ))
            })
            .collect::<Vec<_>>();
        if template.deinit && !lambda_spans.is_empty() {
            return Err(lowering_error(
                LoweringErrorKind::UnsupportedNode,
                lambda_spans[0].1,
            ));
        }
        let unentered_lambda_spans = lambda_spans
            .iter()
            .filter_map(|&(lambda, span)| (!owned.lambda_was_entered(lambda)).then_some(span))
            .collect::<Vec<_>>();
        let mut visited = BTreeSet::new();
        for (ty, span) in roots {
            if unentered_lambda_spans
                .iter()
                .any(|&lambda_span| span_contains(lambda_span, span))
            {
                continue;
            }
            // This pass adds destructor reachability, not general runtime type validation.
            // In particular, a generic source callable has a pure function type whose
            // unresolved parameters must remain under the existing callable planner.
            if typed.is_resource_type(ty) == Some(false) {
                continue;
            }
            // Cleanup uses the concrete enum layout, including when this use is case-refined.
            let layout = match typed.types().get(ty) {
                Some(UnitTypeKind::EnumCase { root, .. }) => *root,
                _ => ty,
            };
            let concrete =
                resolve_concrete_type(typed, layout, substitutions, key.static_self(), span)?;
            if !contains_resource(typed, concrete, &mut BTreeSet::new(), span)? {
                continue;
            }
            if lambda_spans.iter().any(|&(lambda, lambda_span)| {
                span_contains(lambda_span, span) && !resource_lambdas.contains(&lambda)
            }) {
                return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
            }
            schedule_layout(typed, concrete, pending, &mut visited, span)?;
        }
        Ok(())
    }

    fn schedule_layout(
        typed: &CompilationUnitTypes,
        ty: UnitTypeId,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        visited: &mut BTreeSet<UnitTypeId>,
        span: Span,
    ) -> Result<(), LoweringError> {
        if !contains_resource(typed, ty, &mut BTreeSet::new(), span)? || !visited.insert(ty) {
            return Ok(());
        }
        // SPEC-0927：`NetHandle` 的析构是宿主 close helper，没有要调度的源码 drop 体。
        if let Some(UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::NetHandle,
            ..
        }) = typed.types().get(ty)
        {
            return Ok(());
        }
        // Existing nullable class handles own the same inner resource conditionally.
        if let Some(UnitTypeKind::Nullable(inner)) = typed.types().get(ty)
            && let Some(UnitTypeKind::Nominal { declaration, .. }) = typed.types().get(*inner)
            && typed
                .signatures()
                .declaration(*declaration)
                .and_then(|signature| signature.nominal())
                .is_some_and(|nominal| nominal.kind() == NominalKind::Class)
        {
            return schedule_layout(typed, *inner, pending, visited, span);
        }
        // Nullable Box, Rc and map storage drop the inner owner only when present.
        if let Some(UnitTypeKind::Nullable(inner)) = typed.types().get(ty)
            && let Some(UnitTypeKind::Intrinsic { constructor, .. }) = typed.types().get(*inner)
            && matches!(
                constructor,
                IntrinsicTypeConstructor::Box
                    | IntrinsicTypeConstructor::Rc
                    | IntrinsicTypeConstructor::Map
                    | IntrinsicTypeConstructor::MutableMap
            )
        {
            return schedule_layout(typed, *inner, pending, visited, span);
        }
        // Sequential provider storage owns each element; its existing drop glue must
        // reach the same hidden bodies as a direct owner or a concrete value field.
        if let Some(UnitTypeKind::Intrinsic {
            constructor,
            arguments,
        }) = typed.types().get(ty)
            && matches!(
                constructor,
                lang_frontend::type_checking::IntrinsicTypeConstructor::Map
                    | lang_frontend::type_checking::IntrinsicTypeConstructor::MutableMap
            )
        {
            let [key, value] = arguments.as_slice() else {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            };
            schedule_layout(typed, *key, pending, visited, span)?;
            return schedule_layout(typed, *value, pending, visited, span);
        }
        // Box, Rc and sequential storage can all drop their payload; SPEC-0918 Thread drops
        // its joined result.
        // The visited set also terminates traversal through indirect edges.
        if let Some(UnitTypeKind::Intrinsic {
            constructor,
            arguments,
        }) = typed.types().get(ty)
            && matches!(
                constructor,
                IntrinsicTypeConstructor::Box
                    | IntrinsicTypeConstructor::Rc
                    | IntrinsicTypeConstructor::Thread
                    | IntrinsicTypeConstructor::Sender
                    | IntrinsicTypeConstructor::Receiver
                    | IntrinsicTypeConstructor::Array
                    | IntrinsicTypeConstructor::List
                    | IntrinsicTypeConstructor::MutableList
            )
        {
            let [payload] = arguments.as_slice() else {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            };
            return schedule_layout(typed, *payload, pending, visited, span);
        }
        if let Some(UnitTypeKind::EnumCase { root, .. }) = typed.types().get(ty) {
            return schedule_layout(typed, *root, pending, visited, span);
        }
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = typed.types().get(ty)
        else {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        };
        let nominal = typed
            .signatures()
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        if nominal.kind() == NominalKind::EnumClass {
            // One drop routine dispatches on the active tag, so every variant's
            // concrete storage must have its resource bodies registered.
            for payload in resolve_enum_runtime_payload_types(typed, ty, span)?
                .into_iter()
                .flatten()
            {
                schedule_layout(typed, payload, pending, visited, span)?;
            }
            return Ok(());
        }
        // SPEC-0919：没有自身 deinit 的泛型 value class（如 `Channel<T>`）只需调度其具体字段；
        // 没有自身 deinit 的泛型 class（如 `Holder<R>`）的堆 owner 同样只经具体字段析构。
        if matches!(nominal.kind(), NominalKind::ValueClass | NominalKind::Class)
            && !arguments.is_empty()
            && nominal.deinit().is_none()
        {
            for field in resolve_nominal_runtime_field_types(typed, ty, nominal, arguments)? {
                schedule_layout(typed, field, pending, visited, span)?;
            }
            return Ok(());
        }
        if !matches!(nominal.kind(), NominalKind::Class | NominalKind::ValueClass)
            || !arguments.is_empty()
            || !nominal.type_parameters().is_empty()
        {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        // Static interface conformance does not add storage to a concrete owner.
        if let Some(descriptor) = nominal.deinit() {
            if descriptor.owner() != *declaration || descriptor.receiver_type() != ty {
                return Err(lowering_error(LoweringErrorKind::MissingFact, span));
            }
            pending.insert(UnitFunctionInstanceKey::for_deinit(*declaration));
        }
        for field in nominal.fields() {
            schedule_layout(typed, field.ty(), pending, visited, field.span())?;
        }
        Ok(())
    }

    /// Unknown generic classification is not evidence of being pure-memory. Inspect only
    /// the concrete published field recipe to reject unsupported resource wrappers.
    fn contains_resource(
        typed: &CompilationUnitTypes,
        ty: UnitTypeId,
        visiting: &mut BTreeSet<UnitTypeId>,
        span: Span,
    ) -> Result<bool, LoweringError> {
        if let Some(resource) = typed.is_resource_type(ty) {
            return Ok(resource);
        }
        if !visiting.insert(ty) {
            return Ok(false);
        }
        let result = match typed.types().get(ty) {
            Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) => {
                let nominal = typed
                    .signatures()
                    .declaration(*declaration)
                    .and_then(|signature| signature.nominal())
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
                let fields = resolve_nominal_runtime_field_types(typed, ty, nominal, arguments)?;
                let mut resource = false;
                for field in fields {
                    resource |= contains_resource(typed, field, visiting, span)?;
                }
                resource
            }
            Some(UnitTypeKind::Nullable(inner) | UnitTypeKind::StaticSelf(inner)) => {
                contains_resource(typed, *inner, visiting, span)?
            }
            Some(UnitTypeKind::Intrinsic { arguments, .. }) => {
                let mut resource = false;
                for &argument in arguments {
                    resource |= contains_resource(typed, argument, visiting, span)?;
                }
                resource
            }
            // Function type classification says nothing about its capture environment;
            // resource expressions/bindings inside the lambda are rejected above instead.
            Some(_) => false,
            None => return Err(lowering_error(LoweringErrorKind::MissingFact, span)),
        };
        visiting.remove(&ty);
        Ok(result)
    }
}

#[cfg(test)]
mod verify_map_tests {
    //! 普通静态 verifier 正负例；不生成或执行故障程序。
    use crate::ssa::model::*;
    use crate::ssa::model::{Origin, Program, SequentialContainerKind};
    use crate::ssa::verify_ownership::root_exchange::integer::map::*;

    fn origin() -> Origin {
        let mut sources = lang_frontend::source::SourceMap::new();
        let source = sources.add_source("map.ko", "map").unwrap();
        Origin::Source(sources.span(source, 0, 3).unwrap())
    }

    #[test]
    fn map_owned_result_requires_conditional_consuming_extraction() {
        // Local contracts only: no malformed LLVM, fault artifact, or injected execution.
        let mut program = Program::default();
        let module = program.add_module("test");
        let module = program.module_mut(module).unwrap();
        let string = module.add_string_owner_type();
        let result = module.add_map_result_type(string).unwrap();
        assert_eq!(module.nullable_inner(result), Some(string));
        assert_eq!(module.type_ownership(result), Some(Ownership::MoveOnly));
        assert!(module.add_nullable_handle_type(string).is_err());
        let id = module.add_function("read", vec![], origin()).unwrap();
        let function = module.function_mut(id).unwrap();
        let block = function
            .add_block(vec![EntityType::Value(result)], origin())
            .unwrap();
        let EntityId::Value(owner) = function.block(block).unwrap().parameters[0] else {
            panic!("owner")
        };
        let function = module.function(id).unwrap();
        assert!(!verify_map_operation(
            module,
            function,
            &Operation::MapResultUnwrap { result: owner },
            &[EntityType::Value(string)]
        ));
        let boolean = module.aggregate_fields(result).unwrap()[0];
        assert!(!crate::ssa::verify_operation::aggregate_explode_contract(
            module,
            function,
            owner,
            &[EntityType::Value(boolean), EntityType::Value(string)]
        ));
    }

    #[test]
    fn map_get_rejects_an_owned_copy_of_a_move_only_value() {
        let mut program = Program::default();
        let module = program.add_module("test");
        let module = program.module_mut(module).unwrap();
        let string = module.add_string_owner_type();
        let map = module
            .add_map_container_type(MapContainerKind::Map, string, string)
            .unwrap();
        let id = module.add_function("read", vec![], origin()).unwrap();
        let function = module.function_mut(id).unwrap();
        let block = function
            .add_block(
                vec![EntityType::Value(map), EntityType::Value(string)],
                origin(),
            )
            .unwrap();
        let operands = function.block(block).unwrap().parameters.clone();
        let operation = Operation::MapGet {
            owner: operands[0],
            key: operands[1],
        };
        assert!(!verify_map_operation(
            module,
            module.function(id).unwrap(),
            &operation,
            &[EntityType::Value(string)]
        ));
    }

    #[test]
    fn map_queries_accept_a_shared_string_key_and_reject_exclusive_key() {
        for kind in [LoanKind::Shared, LoanKind::Exclusive] {
            let mut program = Program::default();
            let module = program.add_module("test");
            let module = program.module_mut(module).unwrap();
            let string = module.add_string_owner_type();
            let boolean = module.intern_type(SsaTypeKind::Boolean);
            let map = module
                .add_map_container_type(MapContainerKind::Map, string, boolean)
                .unwrap();
            let id = module.add_function("read", vec![], origin()).unwrap();
            let function = module.function_mut(id).unwrap();
            let block = function
                .add_block(
                    vec![
                        EntityType::Value(map),
                        EntityType::Loan {
                            kind,
                            target: string,
                        },
                    ],
                    origin(),
                )
                .unwrap();
            let operands = function.block(block).unwrap().parameters.clone();
            let operation = Operation::MapContains {
                owner: operands[0],
                key: operands[1],
            };
            assert_eq!(
                verify_map_operation(
                    module,
                    module.function(id).unwrap(),
                    &operation,
                    &[EntityType::Value(boolean)]
                ),
                kind == LoanKind::Shared
            );
        }
    }

    #[test]
    fn map_type_verifier_rejects_a_non_hashable_key() {
        let mut program = Program::default();
        let module = program.add_module("test");
        let module = program.module_mut(module).unwrap();
        let integer = module.intern_type(SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        });
        let list = module
            .add_sequential_container_type(SequentialContainerKind::List, integer)
            .unwrap();
        module
            .add_map_container_type(MapContainerKind::Map, list, integer)
            .unwrap();
        assert!(crate::ssa::verify::verify_program(&program).is_err());
    }

    #[test]
    fn map_key_nullable_int_requires_authentic_root_identity() {
        for case in 0..6 {
            let mut program = Program::default();
            let id = program.add_module("test");
            let module = program.module_mut(id).unwrap();
            let int = module.intern_type(SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            });
            let boolean = module.intern_type(SsaTypeKind::Boolean);
            let float = module.intern_type(SsaTypeKind::Float32);
            let inline = module.add_inline_nullable_type(int).unwrap();
            let registered = module.add_map_result_type(int).unwrap();
            let lookalike = module
                .add_aggregate_type("ordinary", vec![boolean, int])
                .unwrap();
            assert_eq!(module.nullable_int_map_key_payload(inline), Some(int));
            assert_eq!(module.nullable_int_map_key_payload(registered), Some(int));
            assert_eq!(module.nullable_int_map_key_payload(lookalike), None);
            let key = match case {
                0 => inline,
                1 => registered,
                2 => lookalike,
                3 => module.add_inline_nullable_type(float).unwrap(),
                4 => module.add_map_result_type(float).unwrap(),
                _ => module.add_aggregate_type("nested", vec![inline]).unwrap(),
            };
            module
                .add_map_container_type(MapContainerKind::Map, key, int)
                .unwrap();
            assert_eq!(
                crate::ssa::verify::verify_program(&program).is_ok(),
                case < 3
            );
        }
    }

    #[test]
    fn map_get_requires_registered_result_identity_instead_of_bare_payload() {
        let mut program = Program::default();
        let module = program.add_module("test");
        let module = program.module_mut(module).unwrap();
        let integer = module.intern_type(SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        });
        let boolean = module.intern_type(SsaTypeKind::Boolean);
        let map = module
            .add_map_container_type(MapContainerKind::Map, integer, integer)
            .unwrap();
        let result = module.add_map_result_type(integer).unwrap();
        assert_eq!(module.add_map_result_type(integer).unwrap(), result);
        let lookalike = module
            .add_aggregate_type("ordinary", vec![boolean, integer])
            .unwrap();
        let id = module.add_function("read", vec![], origin()).unwrap();
        let function = module.function_mut(id).unwrap();
        let block = function
            .add_block(
                vec![EntityType::Value(map), EntityType::Value(integer)],
                origin(),
            )
            .unwrap();
        let operands = function.block(block).unwrap().parameters.clone();
        let operation = Operation::MapGet {
            owner: operands[0],
            key: operands[1],
        };
        for (ty, expected) in [(integer, false), (lookalike, false), (result, true)] {
            assert_eq!(
                verify_map_operation(
                    module,
                    module.function(id).unwrap(),
                    &operation,
                    &[EntityType::Value(ty)]
                ),
                expected
            );
        }
    }

    #[test]
    fn map_result_registry_checks_presence_and_preserves_payload_ownership() {
        for move_only in [false, true] {
            let mut program = Program::default();
            let module = program.add_module("test");
            let module = program.module_mut(module).unwrap();
            let integer = module.intern_type(SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            });
            let boolean = module.intern_type(SsaTypeKind::Boolean);
            let payload = if move_only {
                module.add_string_owner_type()
            } else {
                integer
            };
            let presence = if move_only { boolean } else { integer };
            let result = module
                .add_aggregate_type("invalid query identity", vec![presence, payload])
                .unwrap();
            module.map_results.insert(result, payload);
            if move_only {
                assert_eq!(module.type_ownership(result), Some(Ownership::MoveOnly));
                crate::ssa::verify::verify_program(&program).unwrap();
                continue;
            }
            let errors = crate::ssa::verify::verify_program(&program).unwrap_err();
            assert!(
                format!("{errors:?}").contains(
                    "Map result requires Boolean presence and matching payload ownership"
                )
            );
        }
    }

    #[test]
    fn map_type_verifier_rejects_a_nested_float_field() {
        use crate::ssa::verify::{VerifyErrorKind, VerifyLocation, verify_program};

        let mut program = Program::default();
        let module = program.add_module("test");
        let module = program.module_mut(module).unwrap();
        let float = module.intern_type(SsaTypeKind::Float32);
        let boolean = module.intern_type(SsaTypeKind::Boolean);
        let leaf = module.add_aggregate_type("Leaf", vec![float]).unwrap();
        let composite = module
            .add_aggregate_type("Composite", vec![boolean, leaf])
            .unwrap();
        let map = module
            .add_map_container_type(MapContainerKind::Map, composite, boolean)
            .unwrap();
        let errors = verify_program(&program).unwrap_err();
        assert!(errors.errors.iter().any(|error| {
            error.location == VerifyLocation::Type(map)
                && matches!(
                    error.kind,
                    VerifyErrorKind::InvalidTypeDefinition {
                        reason: "map key must have a supported Hashable representation"
                    }
                )
        }));
    }
}
