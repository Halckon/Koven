//! Type identities and conditional-owner storage demanded by Refine.
use super::*;

/// Intern the source types and the SSA-only storage for conditionally formed Rc owners.
pub(in crate::ssa) fn prepare_types(
    inputs: &RefineInputs<'_>,
    types: &mut crate::ssa::unit_lower::type_lower::UnitTypeLowering,
    module: &mut crate::ssa::model::Module,
) -> Result<(), LoweringError> {
    for ty in subset::type_demands(inputs) {
        types.intern(module, inputs.typed, ty, inputs.span)?;
    }
    if let Some(proof) = inputs.partial_resource {
        for ty in std::iter::once(proof.resource).chain(
            proof
                .additional
                .map(|(ty, _)| ty)
                .filter(|&ty| ty != proof.resource),
        ) {
            let inner = types.intern(module, inputs.typed, ty, inputs.span)?;
            if let Some(carrier) = proof.edge.inline_carrier.filter(|_| ty == proof.resource) {
                if !module
                    .inline_nullable(carrier)
                    .is_some_and(|(expected, _)| expected == inner)
                {
                    return Err(crate::ssa::lowering_support::error(
                        crate::ssa::lowering_support::LoweringErrorKind::InvalidModel,
                        inputs.span,
                    ));
                }
                continue;
            }
            module.add_nullable_handle_type(inner).map_err(|_| {
                crate::ssa::lowering_support::error(
                    crate::ssa::lowering_support::LoweringErrorKind::InvalidModel,
                    inputs.span,
                )
            })?;
        }
    }
    if let Some(proof) = inputs.loop_resource {
        let inner = types.intern(module, inputs.typed, proof.resource, inputs.span)?;
        module.add_nullable_handle_type(inner).map_err(|_| {
            crate::ssa::lowering_support::error(
                crate::ssa::lowering_support::LoweringErrorKind::InvalidModel,
                inputs.span,
            )
        })?;
    }
    for id in inputs.conditional_temporary_ids() {
        // A nested callable's generic arguments may not be bound in the current instance.
        let Some(ty) = inputs
            .typed
            .expression_type(id)
            .and_then(|ty| inputs.concrete(ty))
        else {
            continue;
        };
        let owner = types.intern(module, inputs.typed, ty, inputs.span)?;
        module.add_nullable_handle_type(owner).map_err(|_| {
            crate::ssa::lowering_support::error(
                crate::ssa::lowering_support::LoweringErrorKind::InvalidModel,
                inputs.span,
            )
        })?;
    }
    Ok(())
}

/// The unit's interned type identities, filled in after [`prepare_types`].
pub(in crate::ssa) struct RefineTypes<'t> {
    pub(in crate::ssa) type_ids: &'t BTreeMap<UnitTypeId, SsaTypeId>,
    /// Class owner type to its payload aggregate.
    pub(in crate::ssa) heap_payloads: &'t BTreeMap<SsaTypeId, SsaTypeId>,
    /// (owner type, field symbol) to payload field index; enum roots index case payloads.
    pub(in crate::ssa) field_indices: &'t BTreeMap<(UnitTypeId, UnitSymbolId), usize>,
    /// (tagged union type, case value or type symbol) to (variant, payload aggregate).
    pub(in crate::ssa) enum_payloads: &'t BTreeMap<(SsaTypeId, UnitSymbolId), (usize, SsaTypeId)>,
    /// Registered `$map.result.tX` aggregate types mapped to their payload SSA types.
    pub(in crate::ssa) map_results: &'t BTreeMap<SsaTypeId, SsaTypeId>,
    /// Registered nullable map handle types mapped to their inner `MapContainer` SSA types.
    pub(in crate::ssa) nullable_maps: &'t BTreeMap<SsaTypeId, SsaTypeId>,
    /// Frozen module SSA type table.
    pub(in crate::ssa) ssa_types: &'t [crate::ssa::model::SsaTypeKind],
    pub(in crate::ssa) scoped_owner_type: Option<SsaTypeId>,
}
