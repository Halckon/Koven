//! A borrowed closure may read the current receiver (Guide 07, SPEC-1361).
//!
//! The receiver has no binding symbol of its own. Its capture slot is identified by the
//! classifier's declaration symbol, which name resolution never lists as a value capture.
use super::*;
use lang_frontend::{
    ownership_checking::UnitClosureCaptureDescriptor, type_checking::CompilationUnitTypes,
};

/// The slot identity of a shared `this` capture; `None` for any other capture form.
pub(super) fn slot(
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    capture: &UnitClosureCaptureDescriptor,
) -> Option<UnitSymbolId> {
    let UnitTypeKind::Nominal { declaration, .. } = typed.types().get(capture.ty())? else {
        return None;
    };
    (capture.source() == UnitClosureCaptureSource::This
        && capture.mode() == ClosureCaptureMode::Shared
        && capture.effect() == ClosureCaptureEffect::Borrow)
        .then(|| names.names().declaration_symbol(*declaration))
        .flatten()
}

/// The receiver a thunk reads through its environment, if it captures one.
pub(in crate::ssa::unit_lower) fn thunk_receiver(
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    plan: &CallablePlan,
) -> Option<crate::ssa::refine::RefineReceiver> {
    plan.captures.iter().find_map(|capture| {
        let UnitTypeKind::Nominal { declaration, .. } = typed.types().get(capture.unit_ty)? else {
            return None;
        };
        (names.names().declaration_symbol(*declaration) == Some(capture.symbol)).then_some(
            crate::ssa::refine::RefineReceiver {
                owner: *declaration,
                ty: capture.unit_ty,
                mode: ParameterMode::Borrow,
            },
        )
    })
}
