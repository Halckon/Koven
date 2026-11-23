//! Narrow nested-thunk layout proof; shared access to an owned outer slot.
use super::*;
use lang_frontend::type_checking::{CompilationUnitTypes, IntrinsicTypeConstructor};

pub(super) fn admit(
    owned: &dyn UnitLoweringFacts,
    typed: &CompilationUnitTypes,
    inner: UnitExpressionId,
    outer: UnitExpressionId,
) -> bool {
    let mut nested = owned.captures_of(inner);
    let mut enclosing = owned.captures_of(outer);
    let (Some(nested_capture), Some(enclosing_capture)) = (nested.next(), enclosing.next()) else {
        return false;
    };
    nested.next().is_none()
        && enclosing.next().is_none()
        && matches!(nested_capture.source(), UnitClosureCaptureSource::Symbol(_))
        && nested_capture.source() == enclosing_capture.source()
        && nested_capture.ty() == enclosing_capture.ty()
        && enclosing_capture.mode() == ClosureCaptureMode::Owned
        && enclosing_capture.effect() == ClosureCaptureEffect::Move
        && nested_capture.mode() == ClosureCaptureMode::Shared
        && nested_capture.effect() == ClosureCaptureEffect::Borrow
        && matches!(
            typed.types().get(nested_capture.ty()),
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::List,
                ..
            })
        )
}

type Staged = BTreeMap<
    (
        crate::ssa::lowering_support::callable_instances::SourceToken,
        UnitExpressionId,
    ),
    (Option<UnitExpressionId>, CallablePlan),
>;

pub(super) fn bind_enclosing_thunks(
    staged: Staged,
) -> Result<BTreeMap<CallablePlanKey, CallablePlan>, LoweringError> {
    let thunks = staged
        .iter()
        .map(|(key, (_, plan))| (*key, plan.thunk))
        .collect::<BTreeMap<_, _>>();
    staged
        .into_iter()
        .map(|((source, expression), (enclosing, mut plan))| {
            if let Some(enclosing) = enclosing {
                plan.scope = *thunks
                    .get(&(source, enclosing))
                    .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, plan.span))?;
            }
            Ok(((plan.scope, expression), plan))
        })
        .collect()
}
