//! Explicit named emitter, separate from generic RefineInputs admission.
use super::*;
pub(in crate::ssa) use build::named_rotation::{
    NamedInputs as NamedRotationInputs, ThunkRole as NamedRotationThunkRole,
};

pub(in crate::ssa) fn emit_named_rotation(
    inputs: &NamedRotationInputs<'_>,
    plan: lang_frontend::ownership_checking::UnitRotationBody,
    variants: [&RefineCallable; 3],
    types: &RefineTypes<'_>,
    function: &mut Function,
) -> Result<(), LoweringError> {
    let entry = function.entry_block().ok_or_else(|| {
        crate::ssa::lowering_support::error(
            crate::ssa::lowering_support::LoweringErrorKind::MissingFact,
            inputs.span,
        )
    })?;
    let parameters = function.block(entry).unwrap().parameters.clone();
    let body = build::named_rotation::checked_rotation_builder_body(
        inputs,
        &parameters,
        types,
        &plan,
        variants,
    )?;
    emit::emit(&body, function, entry, &parameters, inputs.span)
}

pub(in crate::ssa) fn emit_named_rotation_thunk(
    inputs: &NamedRotationInputs<'_>,
    types: &RefineTypes<'_>,
    thunk: &RefineThunk,
    role: NamedRotationThunkRole<'_>,
    function: &mut Function,
) -> Result<(), LoweringError> {
    let entry = function.entry_block().ok_or_else(|| {
        crate::ssa::lowering_support::error(
            crate::ssa::lowering_support::LoweringErrorKind::MissingFact,
            inputs.span,
        )
    })?;
    let parameters = function.block(entry).unwrap().parameters.clone();
    let body = build::named_rotation::build_named_thunk(inputs, types, thunk, role, &parameters)?;
    emit::emit(&body, function, entry, &parameters, inputs.span)
}

pub(in crate::ssa) use build::named_rotation::conditional_break::emit as emit_conditional_break;
