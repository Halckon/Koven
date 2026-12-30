//! Feature-only conversion of the checked factory receipt to a concrete call edge.
use super::*;
use crate::ssa::lowering_support::callable_instances::SourceToken;

pub(super) fn selected(
    context: &PlannedBodyContext<'_>,
    proof: &lang_frontend::ownership_checking::PreparedPartialResource,
    item: UnitItemId,
    parsed: &ParsedFile,
    token: SourceToken,
    span: Span,
) -> Result<Option<(FunctionId, Span)>, LoweringError> {
    let fail = || lowering_error(LoweringErrorKind::InvalidModel, span);
    let Some((id, target)) = proof.private_factory_acquisition().ok_or_else(fail)? else {
        return Ok(None);
    };
    if id.source_unit() != item.source_unit() {
        return Err(fail());
    }
    let key = context
        .source_plan
        .call_site(token, id)
        .and_then(|row| row.dispatch_key())
        .ok_or_else(fail)?;
    if key.target() != UnitCallableTarget::Declaration(target) {
        return Err(fail());
    }
    let callee = context.function_ids.get(key).copied().ok_or_else(fail)?;
    let authored = parsed
        .ast()
        .expressions()
        .get(id.expression())
        .map_err(|_| fail())?
        .span();
    Ok(Some((callee, authored)))
}
