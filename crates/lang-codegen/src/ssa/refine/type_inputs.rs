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
    intern_non_empty_map_builders(inputs, types, module)?;
    if let Some(proof) = inputs.partial_resource {
        for ty in std::iter::once(proof.resource).chain(
            proof
                .additional
                .map(|(ty, _)| ty)
                .filter(|&ty| ty != proof.resource),
        ) {
            let inner = types.intern(module, inputs.typed, ty, inputs.span)?;
            if let Some(carrier) = proof.edge.inline_carrier.filter(|_| ty == proof.resource) {
                if module
                    .inline_nullable(carrier)
                    .is_none_or(|(expected, _)| expected != inner)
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
    intern_conditional_owner_slots(inputs, types, module)?;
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

/// ADR-0053：条件拥有的绑定在合流后存为隐藏的 `T?`，该类型不一定在源码中出现。
fn intern_conditional_owner_slots(
    inputs: &RefineInputs<'_>,
    types: &mut crate::ssa::unit_lower::type_lower::UnitTypeLowering,
    module: &mut crate::ssa::model::Module,
) -> Result<(), LoweringError> {
    use crate::ssa::model::SsaTypeKind;
    let Some(facts) = inputs.owned.conditional_owners() else {
        return Ok(());
    };
    for &symbol in facts.symbols() {
        if symbol.source_unit() != inputs.source_unit {
            continue;
        }
        // 嵌套可调用体的泛型实参在当前实例中可能未绑定，由它自己的实例准备。
        let Some(ty) = inputs
            .typed
            .symbol_type(symbol)
            .and_then(|ty| inputs.concrete(ty))
        else {
            continue;
        };
        if inputs.typed.copyability(ty) != lang_frontend::type_checking::Copyability::MoveOnly {
            continue;
        }
        let owner = types.intern(module, inputs.typed, ty, inputs.span)?;
        if matches!(
            inputs.typed.types().get(ty),
            Some(lang_frontend::type_checking::UnitTypeKind::Nullable(_))
        ) {
            continue;
        }
        match module.type_kind(owner) {
            Some(SsaTypeKind::HeapOwner { .. } | SsaTypeKind::SharedOwner { .. }) => {
                module.add_nullable_handle_type(owner)
            }
            Some(SsaTypeKind::MapContainer { .. }) => module.add_nullable_map_type(owner),
            _ => module.add_inline_nullable_type(owner),
        }
        .map_err(|_| {
            crate::ssa::lowering_support::error(
                crate::ssa::lowering_support::LoweringErrorKind::UnsupportedNode,
                inputs.span,
            )
        })?;
    }
    Ok(())
}

/// SPEC-0968：非空 `mapOf` 先在 `MutableMap<K, V>` 上逐个插入再交付只读 Map，
/// 该存储类型不一定以源码类型出现，这里按 Map 的键值登记。
fn intern_non_empty_map_builders(
    inputs: &RefineInputs<'_>,
    types: &mut crate::ssa::unit_lower::type_lower::UnitTypeLowering,
    module: &mut crate::ssa::model::Module,
) -> Result<(), LoweringError> {
    let invalid = || {
        crate::ssa::lowering_support::error(
            crate::ssa::lowering_support::LoweringErrorKind::InvalidModel,
            inputs.span,
        )
    };
    let Some(item) = inputs.scope_span() else {
        return Ok(());
    };
    for descriptor in inputs.typed.map_constructions() {
        let inside = inputs
            .parsed
            .ast()
            .expressions()
            .get(descriptor.expression().expression())
            .is_ok_and(|node| {
                item.start() <= node.span().start() && node.span().end() <= item.end()
            });
        if descriptor.entry_type().is_none()
            || descriptor.expression().source_unit() != inputs.source_unit
            || !inside
        {
            continue;
        }
        let Some(map_ty) = inputs.concrete(descriptor.map_type()) else {
            continue;
        };
        let storage = types.intern(module, inputs.typed, map_ty, inputs.span)?;
        if let Some((crate::ssa::model::MapContainerKind::Map, key, value)) =
            module.map_container(storage)
        {
            module
                .add_map_container_type(crate::ssa::model::MapContainerKind::MutableMap, key, value)
                .map_err(|_| invalid())?;
        }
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
