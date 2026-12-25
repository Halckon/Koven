//! Bind a sealed lexical-resource proof to the exact concrete worker and ABI.
use super::*;
use crate::ssa::{
    model::{Module, SsaTypeKind},
    refine::nullable_lexical::Input,
};
use lang_frontend::ownership_checking::PreparedNullableLexicalResource;

pub(super) fn prepare<'a>(
    proof: &'a PreparedNullableLexicalResource,
    plan: &FunctionPlan,
    parsed: &ParsedFile,
    typed: &CompilationUnitTypes,
    (source_plan, function_ids): (
        &crate::ssa::unit_plan::UnitCallablePlan,
        &BTreeMap<UnitFunctionInstanceKey, FunctionId>,
    ),
    (module, types): (&mut Module, &mut type_lower::UnitTypeLowering),
) -> Result<Input<'a>, LoweringError> {
    let span = plan.instance.span();
    let invalid = || lowering_error(LoweringErrorKind::InvalidModel, span);
    if proof.callable() != UnitItemId::new(plan.instance.source_unit(), plan.function_item)
        || plan.instance.key().is_specialized()
        || !matches!(&plan.body, FunctionPlanBody::Block(body) if *body == proof.body().statement())
        || proof.call().source_unit() != plan.instance.source_unit()
    {
        return Err(invalid());
    }
    let call = parsed
        .ast()
        .expressions()
        .get(proof.call().expression())
        .map_err(|_| invalid())?
        .span();
    if call.source_id() != span.source_id() {
        return Err(invalid());
    }
    let site = source_plan
        .call_site(plan.instance.source_token(), proof.call())
        .ok_or_else(invalid)?;
    let key = site.dispatch_key().ok_or_else(invalid)?;
    if key.is_specialized() || key.target() != proof.callee() || !site.delegation().is_empty() {
        return Err(invalid());
    }
    let callee = function_ids.get(key).copied().ok_or_else(invalid)?;
    let resource = types.intern(module, typed, proof.resource(), span)?;
    let nullable = types.intern(module, typed, proof.nullable_type(), span)?;
    if !matches!(
        module.type_kind(resource),
        Some(SsaTypeKind::HeapOwner { .. })
    ) || !matches!(module.type_kind(nullable),Some(SsaTypeKind::NullableHandle { inner }) if *inner == resource)
        || nullable.module() != resource.module()
    {
        return Err(invalid());
    }
    Ok(Input {
        proof,
        nullable,
        resource,
        callee,
    })
}
