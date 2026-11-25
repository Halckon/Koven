//! Distinct declarations for each proved reaching callable, kept out of the ordinary callable key.
use super::*;
use crate::ssa::{lowering_support::callable_instances::SourceToken, model::CallableSignature};
use lang_frontend::{
    ownership_checking::{UnitClosureCaptureDescriptor, UnitGuardedCaptureLayout},
    type_checking::{CompilationUnitTypes, UnitSequentialIterationBinding},
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Key(SourceToken, UnitExpressionId, u8);

struct ArmDeclaration {
    child: UnitExpressionId,
    environment: SsaTypeId,
    callable: SsaTypeId,
    thunk: FunctionId,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn declare_then_reject(
    module: &mut Module,
    (layouts, token): (&CallableLayouts, SourceToken),
    typed: &CompilationUnitTypes,
    evidence: &UnitGuardedCaptureLayout,
    wrapper: UnitExpressionId,
    ordinal: usize,
    wrapper_span: Span,
    captures: &[&UnitClosureCaptureDescriptor],
    signature: CallableSignature,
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
        if arms
            .insert(
                Key(token, wrapper, arm as u8),
                ArmDeclaration {
                    child,
                    environment,
                    callable,
                    thunk,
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
            .map(|id| function.entity(*id).map(|entity| entity.ty.clone()))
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
    // Declarations are real but no per-arm wrapper body/CFG is emitted yet.
    // Never return a partial module or rewrite the ordinary fallback.
    Err(lowering_error(LoweringErrorKind::UnsupportedNode, span))
}
