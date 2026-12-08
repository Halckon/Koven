//! Concrete variants for a sealed ordinary mixed owned continuation.
use super::*;
use crate::ssa::{
    lowering_support::callable_instances::SourceToken,
    model::SsaTypeKind,
    unit_plan::{UnitCallablePlan, UnitFunctionInstanceKey, UnitPlannedInstance},
};
use lang_frontend::{
    ownership_checking::{
        UnitClosureCaptureDescriptor, UnitMixedOwnedBreak, UnitMixedOwnedWrapper,
    },
    parser::{FunctionBody, FunctionForm, Item, ParsedFile},
    type_checking::{CompilationUnitTypes, UnitCallableTarget, UnitStatementId},
};

#[derive(Default)]
pub(in crate::ssa) struct Pending {
    candidates: BTreeMap<SourceToken, PendingVariant>,
    breaks: BTreeMap<SourceToken, (UnitMixedOwnedBreak, VariantSource)>,
    captures: std::cell::OnceCell<BTreeMap<UnitExpressionId, Option<UnitClosureCaptureDescriptor>>>,
}

struct PendingVariant {
    proof: UnitMixedOwnedWrapper,
    factory_token: SourceToken,
    capture_type: UnitTypeId,
    capture_span: Span,
    body: StatementId,
    return_type: UnitTypeId,
    span: Span,
}

#[derive(Clone)]
pub(in crate::ssa) struct Pair {
    pub(in crate::ssa) proof: UnitMixedOwnedWrapper,
    pub(in crate::ssa) plans: [CallablePlan; 2],
}

impl std::fmt::Debug for Pair {
    fn fmt(&self, fmt: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        fmt.debug_struct("MixedOwnedWrapper")
            .field("proof", &self.proof)
            .finish_non_exhaustive()
    }
}

pub(in crate::ssa) type Pairs = BTreeMap<SourceToken, Pair>;

#[derive(Clone)]
pub(in crate::ssa) struct BreakPair {
    pub(in crate::ssa) proof: UnitMixedOwnedBreak,
    pub(in crate::ssa) plans: [CallablePlan; 2],
}
impl std::fmt::Debug for BreakPair {
    fn fmt(&self, fmt: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        fmt.debug_struct("MixedOwnedBreak")
            .field("proof", &self.proof)
            .finish_non_exhaustive()
    }
}
pub(in crate::ssa) type BreakPairs = BTreeMap<SourceToken, BreakPair>;

pub(super) fn proof<'a>(
    parsed: &ParsedFile,
    instance: &UnitPlannedInstance,
    owned: &'a dyn UnitLoweringFacts,
) -> Option<&'a UnitMixedOwnedWrapper> {
    if !instance.substitutions().is_empty()
        || instance.key().static_self().is_some()
        || !instance.key().callable_arguments().is_empty()
    {
        return None;
    }
    let Item::Function {
        form,
        extension_receiver: None,
        ..
    } = parsed.ast().items().get(instance.item()).ok()?.payload()
    else {
        return None;
    };
    let root = match form {
        FunctionForm::Explicit {
            body: FunctionBody::Block(root),
            ..
        }
        | FunctionForm::ImplicitUnitBlock(root) => *root,
        _ => return None,
    };
    owned.mixed_owned_wrapper(UnitStatementId::new(instance.source_unit(), root))
}

pub(super) fn break_proof<'a>(
    parsed: &ParsedFile,
    instance: &UnitPlannedInstance,
    owned: &'a dyn UnitLoweringFacts,
) -> Option<&'a UnitMixedOwnedBreak> {
    if !instance.substitutions().is_empty()
        || instance.key().static_self().is_some()
        || !instance.key().callable_arguments().is_empty()
    {
        return None;
    }
    let Item::Function {
        form,
        extension_receiver: None,
        ..
    } = parsed.ast().items().get(instance.item()).ok()?.payload()
    else {
        return None;
    };
    let root = match form {
        FunctionForm::Explicit {
            body: FunctionBody::Block(root),
            ..
        }
        | FunctionForm::ImplicitUnitBlock(root) => *root,
        _ => return None,
    };
    let scope = UnitStatementId::new(instance.source_unit(), root);
    owned
        .mixed_owned_break(scope)
        .filter(|proof| proof.scope() == scope)
}

impl Pending {
    pub(super) fn defer_break(
        &mut self,
        instance: &UnitPlannedInstance,
        proof: &UnitMixedOwnedBreak,
        plan: Option<&UnitCallablePlan>,
        typed: &CompilationUnitTypes,
        owned: &dyn UnitLoweringFacts,
        (body, return_type, span): (StatementId, UnitTypeId, Span),
    ) -> Result<(), LoweringError> {
        let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
        let plan = plan.ok_or_else(missing)?;
        let token = instance.source_token();
        let [literal, call] = proof.producers();
        let [root, child, _] = proof.bindings();
        let (wrapper, _) = proof.terminal();
        let ty = typed.expression_type(literal).ok_or_else(missing)?;
        let captures = self.captures.get_or_init(|| {
            let mut by_lambda = BTreeMap::new();
            for capture in owned.captures() {
                by_lambda
                    .entry(capture.lambda())
                    .and_modify(|existing| *existing = None)
                    .or_insert(Some(*capture));
            }
            by_lambda
        });
        let field = captures
            .get(&wrapper)
            .and_then(Option::as_ref)
            .ok_or_else(missing)?;
        let info = typed.call(call).ok_or_else(missing)?;
        let (factory_token, key, returned) = plan
            .direct_callable_return_at(token, call)
            .ok_or_else(missing)?;
        if wrapper.source_unit() != instance.source_unit()
            || field.source() != UnitClosureCaptureSource::Symbol(child)
            || field.mode() != ClosureCaptureMode::Owned
            || field.effect() != ClosureCaptureEffect::Move
            || field.ty() != ty
            || builtin_type(typed, return_type) != Some(BuiltinType::Unit)
            || info.aborts()
            || info.receiver().is_some()
            || !info.arguments().is_empty()
            || info.result_source() != lang_frontend::type_checking::CallableResultSource::Owned
            || info.target()
                != lang_frontend::type_checking::UnitCallTarget::Declaration(proof.factory().0)
            || info.return_type() != ty
            || returned.function_type() != ty
            || !key.type_arguments().is_empty()
            || !key.callable_arguments().is_empty()
            || key.target() != UnitCallableTarget::Declaration(proof.factory().0)
            || plan.callable(returned.callable())
                != Some(
                    &crate::ssa::lowering_support::callable_instances::CallableKey::Lambda {
                        owner: factory_token,
                        expression: proof.factory().1,
                    },
                )
        {
            return Err(missing());
        }
        if self
            .breaks
            .insert(
                token,
                (
                    proof.clone(),
                    VariantSource {
                        token,
                        wrapper,
                        literal,
                        call,
                        root,
                        child,
                        factory_leaf: proof.factory().1,
                        factory_token,
                        capture_type: field.ty(),
                        capture_span: field.reference_span(),
                        body,
                        return_type,
                        span,
                    },
                ),
            )
            .is_some()
        {
            return Err(missing());
        }
        Ok(())
    }

    pub(super) fn contains_break(&self, token: SourceToken) -> bool {
        self.breaks.contains_key(&token)
    }

    pub(super) fn defer(
        &mut self,
        instance: &UnitPlannedInstance,
        proof: &UnitMixedOwnedWrapper,
        plan: Option<&UnitCallablePlan>,
        typed: &CompilationUnitTypes,
        owned: &dyn UnitLoweringFacts,
        source: (StatementId, UnitTypeId, Span),
    ) -> Result<(), LoweringError> {
        let (body, return_type, span) = source;
        let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
        let plan = plan.ok_or_else(missing)?;
        let [literal, call] = proof.producers();
        let (wrapper, _) = proof.terminal();
        let child = proof.bindings()[1];
        let ty = typed.expression_type(literal).ok_or_else(missing)?;
        let captures = self.captures.get_or_init(|| {
            let mut by_lambda = BTreeMap::new();
            for capture in owned.captures() {
                by_lambda
                    .entry(capture.lambda())
                    .and_modify(|existing| *existing = None)
                    .or_insert(Some(*capture));
            }
            by_lambda
        });
        let field = captures
            .get(&wrapper)
            .and_then(Option::as_ref)
            .ok_or_else(missing)?;
        let info = typed.call(call).ok_or_else(missing)?;
        let token = instance.source_token();
        let (factory_token, key, returned) = plan
            .direct_callable_return_at(token, call)
            .ok_or_else(missing)?;
        if field.source() != UnitClosureCaptureSource::Symbol(child)
            || field.mode() != ClosureCaptureMode::Owned
            || field.effect() != ClosureCaptureEffect::Move
            || field.ty() != ty
            || builtin_type(typed, return_type) != Some(BuiltinType::Unit)
            || info.target()
                != lang_frontend::type_checking::UnitCallTarget::Declaration(proof.factory().0)
            || info.receiver().is_some()
            || info.aborts()
            || !info.arguments().is_empty()
            || info.result_source() != lang_frontend::type_checking::CallableResultSource::Owned
            || info.return_type() != ty
            || returned.function_type() != ty
            || !key.type_arguments().is_empty()
            || !key.callable_arguments().is_empty()
            || key.target() != UnitCallableTarget::Declaration(proof.factory().0)
            || plan.callable(returned.callable())
                != Some(
                    &crate::ssa::lowering_support::callable_instances::CallableKey::Lambda {
                        owner: factory_token,
                        expression: proof.factory().1,
                    },
                )
        {
            return Err(missing());
        }
        if self
            .candidates
            .insert(
                token,
                PendingVariant {
                    proof: proof.clone(),
                    factory_token,
                    capture_type: field.ty(),
                    capture_span: field.reference_span(),
                    body,
                    return_type,
                    span,
                },
            )
            .is_some()
        {
            return Err(missing());
        }
        Ok(())
    }

    pub(super) fn contains(&self, token: SourceToken) -> bool {
        self.candidates.contains_key(&token)
    }

    pub(in crate::ssa::unit_lower) fn finish(
        self,
        module: &mut Module,
        plan: &UnitCallablePlan,
        layouts: &CallableLayouts,
        functions: &BTreeMap<UnitFunctionInstanceKey, FunctionId>,
        returns: &BTreeMap<FunctionId, SsaTypeId>,
    ) -> Result<(Pairs, BreakPairs), LoweringError> {
        let ordinary = self
            .candidates
            .into_iter()
            .map(|(token, deferred)| {
                let proof = deferred.proof;
                let (wrapper, _) = proof.terminal();
                let [literal, call] = proof.producers();
                let [root, child, _] = proof.bindings();
                let plans = declare_physical_variants(
                    module,
                    VariantSource {
                        token,
                        wrapper,
                        literal,
                        call,
                        root,
                        child,
                        factory_leaf: proof.factory().1,
                        factory_token: deferred.factory_token,
                        capture_type: deferred.capture_type,
                        capture_span: deferred.capture_span,
                        body: deferred.body,
                        return_type: deferred.return_type,
                        span: deferred.span,
                    },
                    (plan, layouts, functions, returns),
                )?;
                Ok((token, Pair { proof, plans }))
            })
            .collect::<Result<_, LoweringError>>()?;
        let breaks = self
            .breaks
            .into_iter()
            .map(|(token, (proof, source))| {
                let plans =
                    declare_physical_variants(module, source, (plan, layouts, functions, returns))?;
                Ok((token, BreakPair { proof, plans }))
            })
            .collect::<Result<_, LoweringError>>()?;
        Ok((ordinary, breaks))
    }
}

struct VariantSource {
    token: SourceToken,
    wrapper: UnitExpressionId,
    literal: UnitExpressionId,
    call: UnitExpressionId,
    root: UnitSymbolId,
    child: UnitSymbolId,
    factory_leaf: UnitExpressionId,
    factory_token: SourceToken,
    capture_type: UnitTypeId,
    capture_span: Span,
    body: StatementId,
    return_type: UnitTypeId,
    span: Span,
}

fn declare_physical_variants(
    module: &mut Module,
    source: VariantSource,
    (plan, layouts, functions, returns): (
        &UnitCallablePlan,
        &CallableLayouts,
        &BTreeMap<UnitFunctionInstanceKey, FunctionId>,
        &BTreeMap<FunctionId, SsaTypeId>,
    ),
) -> Result<[CallablePlan; 2], LoweringError> {
    let missing = || lowering_error(LoweringErrorKind::MissingFact, source.span);
    let VariantSource {
        token,
        wrapper,
        literal,
        call,
        root,
        child,
        ..
    } = source;
    let (factory, key, _) = plan
        .direct_callable_return_at(token, call)
        .ok_or_else(missing)?;
    let function = functions.get(key).ok_or_else(missing)?;
    let thin = *returns.get(function).ok_or_else(missing)?;
    let returned = layouts
        .get(&(factory, source.factory_leaf))
        .ok_or_else(missing)?;
    if returned.callable != thin
        || returned.environment.is_some()
        || !returned.captures.is_empty()
        || returned.enclosing.is_some()
        || module.type_ownership(thin) != Some(crate::ssa::model::Ownership::MoveOnly)
    {
        return Err(missing());
    }

    let list = layouts.get(&(token, literal)).ok_or_else(missing)?;
    let [field] = list.captures.as_slice() else {
        return Err(missing());
    };
    if factory != source.factory_token
        || layouts.contains_key(&(token, wrapper))
        || field.symbol != root
        || field.mode != ClosureCaptureMode::Owned
        || field.effect != ClosureCaptureEffect::Move
        || list.environment.is_none()
        || !matches!(
            module.type_kind(list.callable),
            Some(SsaTypeKind::ConcreteClosure { .. })
        )
        || !matches!(
            module.type_kind(thin),
            Some(SsaTypeKind::FunctionPointer { .. })
        )
    {
        return Err(missing());
    }
    let signature = module.callable_signature(thin).ok_or_else(missing)?.clone();
    if module.callable_signature(list.callable) != Some(&signature)
        || !signature.parameters.is_empty()
        || !signature.returns.is_empty()
        || signature.never_returns
    {
        return Err(missing());
    }
    let view = module
        .add_callable_view_type(signature.clone())
        .map_err(|_| missing())?;
    let mut plans = Vec::with_capacity(2);
    for (role, ty) in [list.callable, thin].into_iter().enumerate() {
        let identity = format!(
            "unit.mixed.{}.{}.role{role}",
            wrapper.source_unit().index(),
            wrapper.expression().index()
        );
        plans.push(declaration::owned_unit_variant(
            module,
            &identity,
            signature.clone(),
            token,
            declaration::OwnedVariantSource {
                expression: wrapper,
                body: source.body,
                return_type: source.return_type,
                span: source.span,
            },
            vec![CapturePlan {
                symbol: child,
                unit_ty: source.capture_type,
                ty,
                storage: ty,
                callable_view: Some(view),
                concrete_view_source: None,
                mode: ClosureCaptureMode::Owned,
                borrow_kind: None,
                effect: ClosureCaptureEffect::Move,
                span: source.capture_span,
            }],
        )?);
    }
    let plans: [CallablePlan; 2] = plans.try_into().map_err(|_| missing())?;
    Ok(plans)
}

impl Pair {
    pub(in crate::ssa) fn matches(&self, inputs: &crate::ssa::refine::RefineInputs<'_>) -> bool {
        let (scope, _) = self.proof.statements();
        matches!(inputs.body, crate::ssa::refine::RefineBody::Block(root)
            if scope == UnitStatementId::new(inputs.source_unit, root))
            && self.plans.iter().all(|plan| {
                plan.source_token == inputs.source_token
                    && plan.expression == self.proof.terminal().0
            })
            && self.plans[0].callable != self.plans[1].callable
            && self.plans[0].thunk != self.plans[1].thunk
            && self.plans[0].environment != self.plans[1].environment
            && inputs.owned.mixed_owned_wrapper(scope) == Some(&self.proof)
    }

    pub(in crate::ssa) fn field_type(
        &self,
        role: usize,
        symbol: UnitSymbolId,
    ) -> Option<SsaTypeId> {
        let [field] = self.plans.get(role)?.captures.as_slice() else {
            return None;
        };
        (field.symbol == symbol
            && field.mode == ClosureCaptureMode::Owned
            && field.effect == ClosureCaptureEffect::Move)
            .then_some(field.storage)
    }
}

#[cfg(test)]
mod tests;

impl BreakPair {
    pub(in crate::ssa) fn matches(&self, inputs: &crate::ssa::refine::RefineInputs<'_>) -> bool {
        let (wrapper, _) = self.proof.terminal();
        matches!(inputs.body, crate::ssa::refine::RefineBody::Block(root)
            if self.proof.scope() == UnitStatementId::new(inputs.source_unit, root))
            && inputs.owned.mixed_owned_break(self.proof.scope()) == Some(&self.proof)
            && self.plans.iter().all(|plan| {
                plan.source_token == inputs.source_token
                    && plan.source_unit == inputs.source_unit
                    && plan.expression == wrapper
            })
            && self.plans[0].callable != self.plans[1].callable
            && self.plans[0].thunk != self.plans[1].thunk
            && self.plans[0].environment != self.plans[1].environment
    }

    pub(in crate::ssa) fn field_type(&self, role: usize, child: UnitSymbolId) -> Option<SsaTypeId> {
        let [field] = self.plans.get(role)?.captures.as_slice() else {
            return None;
        };
        (field.symbol == child
            && field.mode == ClosureCaptureMode::Owned
            && field.effect == ClosureCaptureEffect::Move)
            .then_some(field.ty)
    }
}

#[cfg(test)]
mod break_tests;
