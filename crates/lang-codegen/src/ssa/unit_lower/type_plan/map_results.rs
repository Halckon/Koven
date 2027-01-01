//! Map result identities must be reserved before any reachable body storage.
use super::*;
use crate::ssa::lowering_support::{
    flattened_heap_map_remove_source, flattened_heap_map_remove_ssa,
};

/// Freeze the exact reachable Map lookup/remove result layout before signatures.
pub(in crate::ssa) fn intern_map_result_types(
    module: &mut Module,
    parsed_by_source: &[&ParsedFile],
    instances: &[UnitPlannedInstance],
    typed: &CompilationUnitTypes,
    types: &mut UnitTypeLowering,
) -> Result<(), LoweringError> {
    let mut results = Vec::new();
    for instance in instances {
        let parsed = parsed_by_source
            .get(instance.source_unit().index())
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, instance.span()))?;
        let descriptors = typed
            .map_gets()
            .iter()
            .map(|get| (get.expression(), get.value_type(), get.result_type(), None))
            .chain(typed.map_removes().iter().map(|remove| {
                (
                    remove.expression(),
                    remove.value_type(),
                    remove.result_type(),
                    Some(remove),
                )
            }));
        for (expression, value_type, result_type, remove) in descriptors {
            if expression.source_unit() != instance.source_unit() {
                continue;
            }
            let span = parsed
                .ast()
                .expressions()
                .get(expression.expression())
                .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, instance.span()))?
                .span();
            if !span_contains(instance.span(), span) {
                continue;
            }
            let concrete = |ty| {
                resolve_concrete_type(
                    typed,
                    ty,
                    instance.substitutions(),
                    instance.key().static_self(),
                    span,
                )
            };
            let value = concrete(value_type)?;
            // Scoped three-state lookup remains unchanged. Only owned remove
            // of the already-nullable canonical heap slot is flattened.
            if matches!(typed.types().get(value), Some(UnitTypeKind::Nullable(_))) {
                let Some(remove) = remove else {
                    return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
                };
                let result = concrete(result_type)?;
                let receiver = remove.receiver();
                let key = remove.key();
                if receiver.source_unit() != expression.source_unit()
                    || key.source_unit() != expression.source_unit()
                {
                    return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
                }
                let receiver_node = parsed
                    .ast()
                    .expressions()
                    .get(receiver.expression())
                    .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?;
                let key_node = parsed
                    .ast()
                    .expressions()
                    .get(key.expression())
                    .map_err(|_| lowering_error(LoweringErrorKind::MissingFact, span))?;
                let key_type = remove.key_type();
                if !instance.substitutions().is_empty()
                    || instance.key().static_self().is_some()
                    || value != value_type
                    || result != result_type
                    || !span_contains(span, receiver_node.span())
                    || !span_contains(span, key_node.span())
                    || !matches!(receiver_node.payload(), Expression::Name)
                    || typed.expression_type(expression) != Some(result)
                    || typed.expression_type(key) != Some(key_type)
                    || !matches!(
                        typed.expression_type(receiver).and_then(|ty| typed.types().get(ty)),
                        Some(UnitTypeKind::Intrinsic { constructor: IntrinsicTypeConstructor::MutableMap, arguments })
                            if arguments.as_slice() == [key_type, value]
                    )
                    || !flattened_heap_map_remove_source(typed, key_type, value, result)
                {
                    return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
                }
                results.push((result, span, Some(key_type)));
            } else {
                let result = concrete(result_type)?;
                types.reserve_map_result(typed, result, span)?;
                results.push((result, span, None));
            }
        }
    }
    for (result, span, flattened_key) in results {
        if let Some(key) = flattened_key {
            let key = types.intern(module, typed, key, span)?;
            let slot = types.intern(module, typed, result, span)?;
            if !flattened_heap_map_remove_ssa(module, key, slot, slot) {
                return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
            }
        } else {
            types.intern_map_result(module, typed, result, span)?;
        }
    }
    Ok(())
}
