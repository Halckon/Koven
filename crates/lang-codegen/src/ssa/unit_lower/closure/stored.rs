//! `Result` 载荷中函数值的唯一具体布局（SPEC-1383）。
//!
//! 沿用 ADR-0009 与 ADR-0034 §4：载荷槽位保存具体闭包，不分配、不做类型擦除。一次编译中流入
//! 同一函数类型载荷的函数值必须布局一致；否则不登记布局，使用处按未支持处理。

use super::*;
use crate::ssa::{
    lowering_support::callable_instances::{CallableKey, CallableToken, SourceToken},
    model::{CallableSignature, SsaTypeKind},
    unit_plan::{UnitCallablePlan, UnitPlannedInstance},
};
use lang_frontend::{
    name_resolution::DeclarationId,
    ownership_checking::UnitCallableOrigin,
    parser::{ParsedFile, Statement},
    type_checking::{CompilationUnitTypes, UnitConstructionTarget},
};

/// 按捕获顺序排列的 owned 捕获类型；空表示裸函数指针。
type Shape = Vec<UnitTypeId>;

/// 每个函数类型的载荷布局：捕获形状已定，SSA 类型在首次使用时建立。
#[derive(Default)]
pub(in crate::ssa) struct StoredCallables {
    /// 内建 `Result` 的声明；只有它的载荷可以保存函数值。
    result: Option<DeclarationId>,
    shapes: BTreeMap<UnitTypeId, Shape>,
    types: BTreeMap<UnitTypeId, SsaTypeId>,
}

impl StoredCallables {
    pub(in crate::ssa::unit_lower) fn holds(&self, declaration: DeclarationId) -> bool {
        self.result == Some(declaration)
    }

    pub(in crate::ssa) fn types(&self) -> &BTreeMap<UnitTypeId, SsaTypeId> {
        &self.types
    }
}

struct Collector<'a> {
    parsed: &'a [&'a ParsedFile],
    instances: BTreeMap<SourceToken, &'a UnitPlannedInstance>,
    plan: &'a UnitCallablePlan,
    typed: &'a CompilationUnitTypes,
    owned: &'a dyn UnitLoweringFacts,
}

/// 收集全部可达 `Ok`/`Err` 构造中的函数实参，为每个函数类型定下唯一形状。同一函数类型出现
/// 第二种布局时不登记；只有类型而没有构造的载荷不会有值，按裸函数指针占位。
pub(in crate::ssa::unit_lower) fn collect(
    parsed: &[&ParsedFile],
    instances: &[UnitPlannedInstance],
    plan: &UnitCallablePlan,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
) -> Result<StoredCallables, LoweringError> {
    let result = names.builtin_result_declaration();
    let callable = |ty| {
        matches!(
            typed.types().get(ty),
            Some(UnitTypeKind::Function { .. } | UnitTypeKind::TypeParameter(_))
        )
    };
    let candidates = typed
        .constructions()
        .iter()
        .filter(|construction| {
            matches!(construction.target(), UnitConstructionTarget::EnumCase(_))
                && matches!(typed.types().get(construction.result_type()),
                    Some(UnitTypeKind::Nominal { declaration, .. }) if Some(*declaration) == result)
        })
        .flat_map(|construction| construction.arguments())
        .filter(|argument| callable(argument.parameter_type()))
        .collect::<Vec<_>>();
    let carried = carried_functions(typed, result);
    let mut stored = StoredCallables {
        result,
        ..StoredCallables::default()
    };
    if carried.is_empty() {
        return Ok(stored);
    }
    let collector = Collector {
        parsed,
        instances: instances
            .iter()
            .map(|instance| (instance.source_token(), instance))
            .collect(),
        plan,
        typed,
        owned,
    };
    let mut conflicts = std::collections::BTreeSet::new();
    for instance in instances {
        for argument in &candidates {
            let value = argument.argument();
            if value.source_unit() != instance.source_unit() {
                continue;
            }
            let span = collector
                .span(value)
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, instance.span()))?;
            if !span_contains(instance.span(), span) {
                continue;
            }
            let ty = resolve_concrete_type(
                typed,
                argument.parameter_type(),
                instance.substitutions(),
                instance.key().static_self(),
                span,
            )?;
            if !carried.contains(&ty) {
                continue;
            }
            let mut shapes = Vec::new();
            if !collector.shapes(instance, value, &mut shapes)? {
                conflicts.insert(ty);
            }
            for shape in shapes {
                if *stored.shapes.entry(ty).or_insert_with(|| shape.clone()) != shape {
                    conflicts.insert(ty);
                }
            }
        }
    }
    for ty in carried {
        stored.shapes.entry(ty).or_default();
    }
    stored.shapes.retain(|ty, _| !conflicts.contains(ty));
    Ok(stored)
}

/// 出现在具体 `Result` 类型实参中的函数类型，其参数与返回值都能直接保存。
fn carried_functions(
    typed: &CompilationUnitTypes,
    result: Option<DeclarationId>,
) -> std::collections::BTreeSet<UnitTypeId> {
    let table = typed.types();
    let storable = |ty: UnitTypeId| {
        matches!(
            builtin_type(typed, ty),
            Some(BuiltinType::Unit | BuiltinType::Nothing)
        ) || super::super::type_lower::is_supported_storage_type(typed, ty)
    };
    table
        .kinds()
        .filter_map(|kind| match kind {
            UnitTypeKind::Nominal {
                declaration,
                arguments,
            } if Some(*declaration) == result => Some(arguments),
            _ => None,
        })
        .flatten()
        .copied()
        .filter(|ty| {
            matches!(table.get(*ty), Some(UnitTypeKind::Function { parameters, return_type, .. })
                if storable(*return_type)
                    && parameters.iter().all(|parameter| storable(parameter.ty())))
        })
        .collect()
}

impl Collector<'_> {
    fn span(&self, id: UnitExpressionId) -> Option<Span> {
        self.parsed
            .get(id.source_unit().index())?
            .ast()
            .expressions()
            .get(id.expression())
            .ok()
            .map(|node| node.span())
    }

    /// 实参可能取到的布局。返回 `false` 表示来源布局不能安全保存。已存入 `Result` 又取出的
    /// 函数值沿用同一槽位布局，不产生新形状；来源不明的值由细化层按实际 SSA 类型再核对。
    fn shapes(
        &self,
        instance: &UnitPlannedInstance,
        id: UnitExpressionId,
        shapes: &mut Vec<Shape>,
    ) -> Result<bool, LoweringError> {
        let parsed = self.parsed[id.source_unit().index()];
        let Ok(node) = parsed.ast().expressions().get(id.expression()) else {
            return Ok(false);
        };
        let at = |expression| UnitExpressionId::new(id.source_unit(), expression);
        let tail = |statement| branch_tail(parsed, statement).map(at);
        let mut branches = Vec::new();
        match node.payload() {
            Expression::Group { expression } => {
                return self.shapes(instance, at(*expression), shapes);
            }
            Expression::Lambda { .. } => {
                return self.lambda(instance.source_token(), id, shapes);
            }
            Expression::If {
                then_branch,
                else_branch,
                ..
            } => {
                branches.extend(tail(*then_branch));
                branches.extend(else_branch.and_then(tail));
            }
            Expression::When { entries, .. } => {
                branches.extend(entries.iter().filter_map(|entry| tail(entry.body)));
            }
            _ => {
                return match self.owned.callable_origin(id).map(|fact| fact.origin()) {
                    Some(UnitCallableOrigin::Lambda(lambda)) => {
                        self.lambda(instance.source_token(), lambda, shapes)
                    }
                    Some(UnitCallableOrigin::KnownFunction(_)) => {
                        shapes.push(Shape::new());
                        Ok(true)
                    }
                    Some(UnitCallableOrigin::Parameter(_)) => Ok(false),
                    Some(UnitCallableOrigin::FactoryResult(call)) => {
                        self.returned(instance.source_token(), call, shapes)
                    }
                    None if matches!(node.payload(), Expression::Call { .. }) => {
                        self.returned(instance.source_token(), id, shapes)
                    }
                    None => Ok(true),
                };
            }
        }
        for branch in branches {
            // 发散分支（`return`、`error`）不产生函数值。
            if self.typed.expression_type(branch).is_some_and(|branch| {
                builtin_type(self.typed, branch) == Some(BuiltinType::Nothing)
            }) {
                continue;
            }
            if !self.shapes(instance, branch, shapes)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn returned(
        &self,
        source: SourceToken,
        call: UnitExpressionId,
        shapes: &mut Vec<Shape>,
    ) -> Result<bool, LoweringError> {
        let Some((_, _, returned)) = self.plan.direct_callable_return_at(source, call) else {
            return Ok(false);
        };
        self.token(returned.callable(), shapes)
    }

    fn token(&self, token: CallableToken, shapes: &mut Vec<Shape>) -> Result<bool, LoweringError> {
        match self.plan.callable(token) {
            Some(CallableKey::Lambda { owner, expression }) => {
                self.lambda(*owner, *expression, shapes)
            }
            Some(CallableKey::KnownFunction { .. }) => {
                shapes.push(Shape::new());
                Ok(true)
            }
            None => Ok(false),
        }
    }

    fn lambda(
        &self,
        owner: SourceToken,
        lambda: UnitExpressionId,
        shapes: &mut Vec<Shape>,
    ) -> Result<bool, LoweringError> {
        let Some(instance) = self.instances.get(&owner) else {
            return Ok(false);
        };
        let Some(shape) = shape_of(self.typed, self.owned, instance, lambda)? else {
            return Ok(false);
        };
        shapes.push(shape);
        Ok(true)
    }
}

/// 只含 owned、非函数捕获的 lambda 的形状；借用捕获与嵌套函数值不能存入载荷。
fn shape_of(
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    instance: &UnitPlannedInstance,
    lambda: UnitExpressionId,
) -> Result<Option<Shape>, LoweringError> {
    let mut shape = Shape::new();
    for capture in owned.captures_of(lambda) {
        let ty = resolve_concrete_type(
            typed,
            capture.ty(),
            instance.substitutions(),
            instance.key().static_self(),
            capture.reference_span(),
        )?;
        if capture.mode() != ClosureCaptureMode::Owned
            || matches!(typed.types().get(ty), Some(UnitTypeKind::Function { .. }))
        {
            return Ok(None);
        }
        shape.push(ty);
    }
    Ok(Some(shape))
}

fn branch_tail(parsed: &ParsedFile, statement: StatementId) -> Option<ExpressionId> {
    match parsed.ast().statements().get(statement).ok()?.payload() {
        Statement::Expression { expression } => Some(*expression),
        Statement::Block { elements } | Statement::ControlBody { elements } => {
            branch_tail(parsed, *elements.last()?)
        }
        _ => None,
    }
}

/// 建立（或取回）函数类型 `ty` 作为 `Result` 载荷的 SSA 类型。
pub(in crate::ssa::unit_lower) fn intern(
    types: &mut UnitTypeLowering,
    module: &mut Module,
    typed: &CompilationUnitTypes,
    ty: UnitTypeId,
    span: Span,
) -> Result<SsaTypeId, LoweringError> {
    if let Some(stored) = types.stored_callables().types.get(&ty) {
        return Ok(*stored);
    }
    let unsupported = || lowering_error(LoweringErrorKind::UnsupportedNode, span);
    let shape = types
        .stored_callables()
        .shapes
        .get(&ty)
        .cloned()
        .ok_or_else(unsupported)?;
    let Some(UnitTypeKind::Function {
        parameters,
        return_type,
        ..
    }) = typed.types().get(ty).cloned()
    else {
        return Err(lowering_error(LoweringErrorKind::MissingFact, span));
    };
    let mut entities = Vec::with_capacity(parameters.len());
    for parameter in parameters {
        let target = types.intern_nested(module, typed, parameter.ty(), span)?;
        entities.push(match parameter.mode() {
            ParameterMode::Value => EntityType::Value(target),
            ParameterMode::Borrow => EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            ParameterMode::Inout => EntityType::Loan {
                kind: LoanKind::Exclusive,
                target,
            },
        });
    }
    let result = builtin_type(typed, return_type);
    let returns = if matches!(result, Some(BuiltinType::Unit | BuiltinType::Nothing)) {
        Vec::new()
    } else {
        vec![types.intern_nested(module, typed, return_type, span)?]
    };
    let fields = shape
        .into_iter()
        .map(|capture| types.intern_nested(module, typed, capture, span))
        .collect::<Result<Vec<_>, _>>()?;
    let captures = fields
        .iter()
        .map(|&ty| ClosureCaptureType {
            mode: SsaCaptureMode::Owned,
            ty,
        })
        .collect();
    let (stored, _, _) = declaration::lambda_abi(
        module,
        &format!("stored.callable.u{}", ty.index()),
        CallableSignature {
            parameters: entities.clone(),
            returns,
            never_returns: result == Some(BuiltinType::Nothing),
        },
        entities,
        fields,
        captures,
        span,
    )?;
    types.stored_callables_mut().types.insert(ty, stored);
    Ok(stored)
}

/// 形状与载荷布局相同的 lambda 直接使用载荷的闭包类型，存入时无需转换。
pub(super) fn lambda_type(
    types: &mut UnitTypeLowering,
    module: &mut Module,
    facts: (&CompilationUnitTypes, &dyn UnitLoweringFacts),
    instance: &UnitPlannedInstance,
    lambda: UnitExpressionId,
    captures: &[ClosureCaptureType],
    span: Span,
) -> Result<Option<(SsaTypeId, SsaTypeId)>, LoweringError> {
    let (typed, owned) = facts;
    if captures.is_empty() || types.stored_callables().shapes.is_empty() {
        return Ok(None);
    }
    let ty = typed
        .expression_type(lambda)
        .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
    let ty = resolve_concrete_type(
        typed,
        ty,
        instance.substitutions(),
        instance.key().static_self(),
        span,
    )?;
    let Some(expected) = types.stored_callables().shapes.get(&ty).cloned() else {
        return Ok(None);
    };
    if shape_of(typed, owned, instance, lambda)?.as_ref() != Some(&expected) {
        return Ok(None);
    }
    let callable = types.intern_stored_callable(module, typed, ty, span)?;
    match module.type_kind(callable) {
        Some(SsaTypeKind::ConcreteClosure {
            environment,
            captures: stored,
            ..
        }) if stored == captures => Ok(Some((callable, *environment))),
        _ => Err(lowering_error(LoweringErrorKind::InvalidModel, span)),
    }
}
