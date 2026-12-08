//! Distinct declarations for each proved reaching callable, kept out of the ordinary callable key.
use super::*;
use crate::ssa::{lowering_support::callable_instances::SourceToken, model::CallableSignature};
use lang_frontend::{
    ownership_checking::{UnitClosureCaptureDescriptor, UnitGuardedCaptureLayout},
    type_checking::{CompilationUnitTypes, UnitSequentialIterationBinding},
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::ssa) struct Key(SourceToken, UnitExpressionId, u8);

pub(in crate::ssa) type GuardedPlans = BTreeMap<Key, ArmDeclaration>;

pub(in crate::ssa) struct ArmDeclaration {
    child: UnitExpressionId,
    environment: SsaTypeId,
    callable: SsaTypeId,
    thunk: FunctionId,
    pub(in crate::ssa) plan: CallablePlan,
    pub(in crate::ssa) reject_at: Span,
    evidence: UnitGuardedCaptureLayout,
    index: usize,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn declare(
    module: &mut Module,
    (layouts, token): (&CallableLayouts, SourceToken),
    typed: &CompilationUnitTypes,
    evidence: &UnitGuardedCaptureLayout,
    wrapper: UnitExpressionId,
    ordinal: usize,
    wrapper_span: Span,
    captures: &[&UnitClosureCaptureDescriptor],
    signature: CallableSignature,
    mut make_plan: impl FnMut(SsaTypeId, SsaTypeId, FunctionId, CapturePlan) -> CallablePlan,
    plans: &mut GuardedPlans,
) -> Result<(), LoweringError> {
    let [capture] = captures else {
        return Err(lowering_error(LoweringErrorKind::MissingFact, wrapper_span));
    };
    let span = capture.reference_span();
    let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
    let invalid = || lowering_error(LoweringErrorKind::InvalidModel, span);
    let children @ [captured, empty] = evidence.children();
    let (provider, element) = evidence.provider();
    if evidence.wrapper() != wrapper
        || provider.source_unit() != wrapper.source_unit()
        || element.source_unit() != wrapper.source_unit()
        || children
            .iter()
            .any(|child| child.source_unit() != wrapper.source_unit())
        || !matches!(typed.sequential_iteration(provider).map(|p| p.binding()),
            Some(UnitSequentialIterationBinding::Name(symbol)) if *symbol == element)
        || capture.source() != UnitClosureCaptureSource::Symbol(evidence.selected())
        || capture.mode() != ClosureCaptureMode::Owned
        || capture.effect() != ClosureCaptureEffect::Move
        || captured == empty
    {
        return Err(missing());
    }
    let (left, right) = layouts
        .get(&(token, captured))
        .zip(layouts.get(&(token, empty)))
        .ok_or_else(missing)?;
    if left.environment.is_none()
        || !matches!(left.captures.as_slice(), [field] if field.symbol == element
            && field.mode == ClosureCaptureMode::Shared && field.effect == ClosureCaptureEffect::Borrow)
        || right.environment.is_some()
        || !right.captures.is_empty()
        || left.callable == right.callable
        || left.enclosing.is_some()
        || right.enclosing.is_some()
    {
        return Err(missing());
    }
    let mut arms = BTreeMap::new();
    for (arm, (child, layout)) in [(captured, left), (empty, right)].into_iter().enumerate() {
        let identity = format!(
            "unit.lambda.f{}.s{}.e{}.guard{}",
            ordinal,
            wrapper.source_unit().index(),
            wrapper.expression().index(),
            arm
        );
        let (callable, environment, parameters) = declaration::environment(
            module,
            &identity,
            signature.clone(),
            signature.parameters.clone(),
            vec![layout.callable],
            vec![ClosureCaptureType {
                mode: SsaCaptureMode::Owned,
                ty: layout.callable,
            }],
            wrapper_span,
        )?;
        let thunk = declaration::thunk(
            module,
            &identity,
            callable,
            signature.returns.clone(),
            parameters,
            wrapper_span,
        )?;
        let view = module
            .add_callable_view_type(signature.clone())
            .map_err(|_| invalid())?;
        let plan = make_plan(
            callable,
            environment,
            thunk,
            CapturePlan {
                symbol: evidence.selected(),
                unit_ty: capture.ty(),
                ty: layout.callable,
                storage: layout.callable,
                callable_view: Some(view),
                concrete_view_source: None,
                mode: ClosureCaptureMode::Owned,
                borrow_kind: None,
                effect: ClosureCaptureEffect::Move,
                span,
            },
        );
        if arms
            .insert(
                Key(token, wrapper, arm as u8),
                ArmDeclaration {
                    child,
                    environment,
                    callable,
                    thunk,
                    plan,
                    reject_at: span,
                    evidence: evidence.clone(),
                    index: arm,
                },
            )
            .is_some()
        {
            return Err(invalid());
        }
    }
    let a = arms.get(&Key(token, wrapper, 0)).ok_or_else(invalid)?;
    let b = arms.get(&Key(token, wrapper, 1)).ok_or_else(invalid)?;
    if a.thunk == b.thunk || a.environment == b.environment || a.callable == b.callable {
        return Err(invalid());
    }
    for (arm, (child, layout)) in [(a, (captured, left)), (b, (empty, right))] {
        let function = module.function(arm.thunk).ok_or_else(invalid)?;
        let (environment, fields) = module.concrete_closure(arm.callable).ok_or_else(invalid)?;
        let [entry] = function.blocks.as_slice() else {
            return Err(invalid());
        };
        let expected_parameters = std::iter::once(EntityType::Loan {
            kind: LoanKind::Shared,
            target: environment,
        })
        .chain(signature.parameters.iter().cloned());
        if !entry
            .parameters
            .iter()
            .map(|id| function.entity(*id).map(|entity| entity.ty))
            .eq(expected_parameters.map(Some))
        {
            return Err(invalid());
        }
        if arm.child != child
            || environment != arm.environment
            || module.aggregate_fields(environment) != Some(&[layout.callable])
            || !matches!(fields, [field] if field.ty == layout.callable && field.mode == SsaCaptureMode::Owned)
            || function.origin != Origin::Source(wrapper_span)
            || module.callable_signature(arm.callable) != Some(&signature)
            || function.return_types != signature.returns
            || function.never_returns != signature.never_returns
        {
            return Err(invalid());
        }
    }
    for (key, arm) in arms {
        if plans.insert(key, arm).is_some() {
            return Err(invalid());
        }
    }
    Ok(())
}

impl ArmDeclaration {
    /// Check the actual Refine body before the caller-CFG fallback rejects the unit.
    pub(in crate::ssa) fn verify_body(&self, module: &Module) -> Result<(), LoweringError> {
        use crate::ssa::model::{EntityId, TerminatorKind};
        let invalid = || lowering_error(LoweringErrorKind::InvalidModel, self.reject_at);
        let function = module.function(self.thunk).ok_or_else(invalid)?;
        let [body] = function.blocks.as_slice() else {
            return Err(invalid());
        };
        let [EntityId::Loan(env)] = body.parameters.as_slice() else {
            return Err(invalid());
        };
        let [field, opened, call, close_view, close_field] = function.instructions.as_slice()
        else {
            return Err(invalid());
        };
        let ([EntityId::Loan(slot)], [EntityId::Loan(view)]) =
            (field.results.as_slice(), opened.results.as_slice())
        else {
            return Err(invalid());
        };
        if !matches!(field.operation, Operation::SharedFieldLoan { base, field: 0 } if base == *env)
            || !matches!(opened.operation, Operation::CallableViewOf { source } if source == *slot)
            || !matches!(&call.operation, Operation::CallableInvokeView { view: invoked, arguments }
                if invoked == view && arguments.is_empty())
            || !matches!(close_view.operation, Operation::BorrowEnd { loan } if loan == *view)
            || !matches!(close_field.operation, Operation::BorrowEnd { loan } if loan == *slot)
            || !matches!(body.terminator.as_ref().map(|term| &term.kind),
                Some(TerminatorKind::Return { values }) if values.is_empty())
        {
            return Err(invalid());
        }
        let mut errors = Vec::new();
        crate::ssa::verify::verify_function_structure(module, function, &mut errors);
        if errors.is_empty() {
            crate::ssa::verify::verify_cfg_types(module, function, &mut errors);
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}

pub(in crate::ssa) type RefineGuardedIndex = BTreeMap<
    FunctionId,
    BTreeMap<
        lang_frontend::type_checking::UnitStatementId,
        crate::ssa::refine::RefineGuardedCapture,
    >,
>;

pub(in crate::ssa) fn refine_captures(
    guarded: &GuardedPlans,
) -> Result<RefineGuardedIndex, LoweringError> {
    use crate::ssa::refine::{GuardedWrapper, RefineGuardedCapture};
    let mut pending = BTreeMap::new();
    for arm in guarded.values() {
        let [left, right] = pending
            .entry((arm.plan.scope, arm.evidence.provider().0))
            .or_insert([None, None]);
        let slot = if arm.index == 0 { left } else { right };
        if slot.replace(arm).is_some() {
            return Err(lowering_error(
                LoweringErrorKind::InvalidModel,
                arm.reject_at,
            ));
        }
    }
    let mut result = RefineGuardedIndex::new();
    for ((scope, provider), arms) in pending {
        let [Some(left), Some(right)] = arms else {
            return Err(LoweringError {
                kind: LoweringErrorKind::MissingFact,
                span: None,
            });
        };
        if left.evidence != right.evidence {
            return Err(lowering_error(
                LoweringErrorKind::InvalidModel,
                left.reject_at,
            ));
        }
        let wrapper = |arm: &ArmDeclaration| GuardedWrapper {
            callable: arm.callable,
            thunk: arm.thunk,
        };
        result.entry(scope).or_default().insert(
            provider,
            RefineGuardedCapture {
                evidence: left.evidence.clone(),
                wrappers: [wrapper(left), wrapper(right)],
            },
        );
    }
    Ok(result)
}
