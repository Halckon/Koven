//! Ordinary Map.remove admission; nullable results are not by-value lookups.
use super::*;

impl Checker<'_, '_> {
    pub(super) fn map_remove(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.map_remove(id) else {
            return false;
        };
        let Some(map_ty) = self.expression_type_of(descriptor.receiver()) else {
            return false;
        };
        let Some((key_ty, value_ty)) = self.map_kv(map_ty) else {
            return false;
        };
        let res_ty = self.c(descriptor.result_type());
        if descriptor.expression() != id
            || descriptor.receiver().source_unit() != self.inputs.source_unit
            || descriptor.key().source_unit() != self.inputs.source_unit
            || self.c(descriptor.key_type()) != key_ty
            || self.c(descriptor.value_type()) != value_ty
            || self.expression_type(expression) != Some(res_ty)
        {
            return false;
        }
        let flattened = matches!(self.kind(value_ty), Some(UnitTypeKind::Nullable(_)));
        let shape_ok = if flattened {
            crate::ssa::lowering_support::flattened_heap_map_remove_source(
                self.inputs.typed,
                key_ty,
                value_ty,
                res_ty,
            ) && self.expression_type_of(descriptor.key()) == Some(key_ty)
                && self
                    .inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(descriptor.receiver().expression())
                    .is_ok_and(|node| matches!(node.payload(), Expression::Name))
                && self
                    .named_container_binding(descriptor.receiver().expression(), map_ty)
                    .is_some_and(|symbol| {
                        matches!(
                            self.parameter_mode(symbol),
                            None | Some(ParameterMode::Inout)
                        )
                    })
        } else {
            (self.scalar(value_ty)
                || matches!(
                    self.kind(value_ty),
                    Some(UnitTypeKind::Builtin(
                        BuiltinType::Float | BuiltinType::Double
                    ))
                )
                || self.range_type(value_ty)
                || self.enum_type(value_ty)
                || self.value_class(value_ty)
                || self.view_inner(value_ty))
                && matches!(self.kind(res_ty), Some(UnitTypeKind::Nullable(inner)) if *inner == value_ty)
        };
        if !shape_ok
            || !matches!(
                self.kind(map_ty),
                Some(UnitTypeKind::Intrinsic {
                    constructor: IntrinsicTypeConstructor::MutableMap,
                    ..
                })
            )
            || !self.mutable_container(descriptor.receiver().expression(), map_ty)
        {
            return false;
        }
        self.note_nullable(res_ty);
        let key = descriptor.key().expression();
        let ok = self.map_query_key(key, key_ty);
        self.migrated |= ok;
        ok
    }
}
