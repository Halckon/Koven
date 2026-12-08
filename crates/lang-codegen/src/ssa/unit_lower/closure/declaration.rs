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

pub(super) fn lambda_abi(
    module: &mut Module,
    identity: &str,
    signature: CallableSignature,
    parameters: Vec<EntityType>,
    fields: Vec<SsaTypeId>,
    captures: Vec<ClosureCaptureType>,
    span: Span,
) -> Result<(SsaTypeId, Option<SsaTypeId>, Vec<EntityType>), LoweringError> {
    if captures.is_empty() {
        let callable = module
            .add_function_pointer_signature(signature)
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
        Ok((callable, None, parameters))
    } else {
        let (callable, environment, parameters) = environment(
            module, identity, signature, parameters, fields, captures, span,
        )?;
        Ok((callable, Some(environment), parameters))
    }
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

/// Source identity and body retained by each concrete variant declaration.
#[derive(Clone, Copy)]
pub(super) struct OwnedVariantSource {
    pub(super) expression: UnitExpressionId,
    pub(super) body: StatementId,
    pub(super) return_type: UnitTypeId,
    pub(super) span: Span,
}

/// Declare one zero-argument Unit variant with already authenticated owned fields.
/// Source receipt, lane selection and body lowering remain the caller's responsibility.
pub(super) fn owned_unit_variant(
    module: &mut Module,
    identity: &str,
    signature: CallableSignature,
    token: crate::ssa::lowering_support::callable_instances::SourceToken,
    source: OwnedVariantSource,
    captures: Vec<CapturePlan>,
) -> Result<CallablePlan, LoweringError> {
    let OwnedVariantSource {
        expression,
        body,
        return_type,
        span,
    } = source;
    let invalid = || lowering_error(LoweringErrorKind::InvalidModel, span);
    if !signature.parameters.is_empty()
        || !signature.returns.is_empty()
        || signature.never_returns
        || captures.is_empty()
        || captures.iter().any(|capture| {
            capture.mode != ClosureCaptureMode::Owned
                || capture.effect != ClosureCaptureEffect::Move
                || capture.storage != capture.ty
        })
    {
        return Err(invalid());
    }
    let fields: Vec<_> = captures.iter().map(|capture| capture.storage).collect();
    let (callable, environment, parameters) = environment(
        module,
        identity,
        signature,
        vec![],
        fields.clone(),
        fields
            .iter()
            .copied()
            .map(|ty| ClosureCaptureType {
                mode: SsaCaptureMode::Owned,
                ty,
            })
            .collect(),
        span,
    )?;
    let thunk = thunk(module, identity, callable, vec![], parameters, span)?;
    if module.aggregate_fields(environment) != Some(fields.as_slice()) {
        return Err(invalid());
    }
    Ok(CallablePlan {
        scope: thunk,
        enclosing: None,
        source_token: token,
        source_unit: expression.source_unit(),
        expression,
        callable,
        environment: Some(environment),
        thunk,
        body,
        span,
        parameter_symbols: vec![],
        parameter_modes: vec![],
        return_type,
        result_expression: None,
        captures,
        substitutions: BTreeMap::new(),
        static_self: None,
    })
}

/// A lambda thunk body description for the refinement layer (SPEC-0370, ADR-0034).
pub(in crate::ssa) fn refine_thunk(plan: &CallablePlan) -> crate::ssa::refine::RefineThunk {
    crate::ssa::refine::RefineThunk {
        direct_capture_call: None,
        expression: plan.expression,
        enclosing: plan.enclosing,
        body: plan.body,
        result: plan.result_expression,
        environment: plan.environment,
        captures: plan
            .captures
            .iter()
            .map(|capture| crate::ssa::refine::RefineThunkCapture {
                symbol: capture.symbol,
                ty: capture.unit_ty,
                target: capture.ty,
                captured_view: capture.concrete_view_source.is_some(),
                storage: capture.storage,
                callable_view: capture.callable_view,
                mode: capture.mode,
                borrow_kind: capture.borrow_kind,
                span: capture.span,
            })
            .collect(),
    }
}

pub(super) fn lambda_tail_expression(
    parsed: &lang_frontend::parser::ParsedFile,
    body: StatementId,
    span: Span,
) -> Result<ExpressionId, LoweringError> {
    use lang_frontend::parser::Statement;

    let body = parsed
        .ast()
        .statements()
        .get(body)
        .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?;
    let Statement::LambdaBody { elements } = body.payload() else {
        return Err(lowering_error(LoweringErrorKind::MissingFact, span));
    };
    let last = elements
        .last()
        .copied()
        .ok_or_else(|| lowering_error(LoweringErrorKind::UnsupportedNode, span))?;
    let last = parsed
        .ast()
        .statements()
        .get(last)
        .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?;
    let Statement::Expression { expression } = last.payload() else {
        return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
    };
    Ok(*expression)
}

pub(super) fn direct_reference_symbol(
    parsed: &lang_frontend::parser::ParsedFile,
    expression: ExpressionId,
    references: &BTreeMap<(usize, usize), UnitSymbolId>,
) -> Option<UnitSymbolId> {
    let node = parsed.ast().expressions().get(expression).ok()?;
    match node.payload() {
        Expression::Name => references.get(&span_key(node.span())).copied(),
        Expression::Group { expression } => {
            direct_reference_symbol(parsed, *expression, references)
        }
        _ => None,
    }
}
