//! ADR-0034: only an actual Borrow function formal has an incoming callable view.
//! A local with the same type does not establish any environment layout.
use super::{
    CompilationUnitTypes, UnitFunctionInstanceKey, UnitTypeId, UnitTypeKind,
    unit_callable_signature,
};
use lang_frontend::{
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitClosureCaptureDescriptor,
        UnitClosureCaptureSource,
    },
    type_checking::ParameterMode,
};

pub(in crate::ssa) fn is_borrow_view_capture(
    typed: &CompilationUnitTypes,
    owner: &UnitFunctionInstanceKey,
    capture: UnitClosureCaptureDescriptor,
    concrete: UnitTypeId,
) -> bool {
    let UnitClosureCaptureSource::Symbol(symbol) = capture.source() else {
        return false;
    };
    matches!(
        typed.types().get(concrete),
        Some(UnitTypeKind::Function { .. })
    ) && capture.mode() == ClosureCaptureMode::Shared
        && capture.effect() == ClosureCaptureEffect::Borrow
        && capture.borrow_kind() == Some(LoanKind::Shared)
        && typed.symbol_type(symbol) == Some(capture.ty())
        && unit_callable_signature(typed, owner.target()).is_some_and(|signature| {
            signature.parameters().iter().any(|parameter| {
                parameter.symbol() == Some(symbol)
                    && parameter.mode() == ParameterMode::Borrow
                    && parameter.ty() == capture.ty()
            })
        })
}
