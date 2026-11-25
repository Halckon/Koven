//! Shared concrete callable and thunk declaration, without body or routing authority.
use super::*;
use crate::ssa::model::CallableSignature;

pub(super) fn environment(
    module: &mut Module,
    identity: &str,
    signature: CallableSignature,
    mut parameters: Vec<EntityType>,
    fields: Vec<SsaTypeId>,
    captures: Vec<ClosureCaptureType>,
    span: Span,
) -> Result<(SsaTypeId, SsaTypeId, Vec<EntityType>), LoweringError> {
    let environment = module
        .add_aggregate_type(format!("{identity}.environment"), fields)
        .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
    let callable = module
        .add_concrete_closure_signature(
            format!("{identity}.closure"),
            signature,
            environment,
            captures,
        )
        .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
    parameters.insert(
        0,
        EntityType::Loan {
            kind: LoanKind::Shared,
            target: environment,
        },
    );
    Ok((callable, environment, parameters))
}

pub(super) fn thunk(
    module: &mut Module,
    identity: &str,
    callable: SsaTypeId,
    returns: Vec<SsaTypeId>,
    parameters: Vec<EntityType>,
    span: Span,
) -> Result<FunctionId, LoweringError> {
    let signature = module
        .callable_signature(callable)
        .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
    let never_returns = signature.never_returns;
    let thunk = module
        .add_function(format!("{identity}.thunk"), returns, Origin::Source(span))
        .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
    let function = module
        .function_mut(thunk)
        .ok_or_else(|| lowering_error(LoweringErrorKind::InvalidModel, span))?;
    function.never_returns = never_returns;
    function
        .add_block(parameters, Origin::Source(span))
        .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
    Ok(thunk)
}
