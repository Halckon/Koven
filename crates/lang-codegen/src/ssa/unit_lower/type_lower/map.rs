use lang_frontend::{
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypes, Copyability, IntrinsicTypeConstructor, UnitTypeId,
        UnitTypeKind,
    },
};

use super::{
    UnitTypeLowering, is_floating_map_key, is_inline_nullable_inner, is_supported_nullable_inner,
    lowering_error,
};
use crate::ssa::{
    LoweringError, LoweringErrorKind,
    model::{Module, SsaTypeId, SsaTypeKind, TypeOrigin},
};

impl UnitTypeLowering {
    /// 在登记任何布局之前声明 Map 结果类型：`V` 的布局可能经 `List<V?>` 先到达 `V?`。
    pub(in crate::ssa::unit_lower) fn reserve_map_result(
        &mut self,
        typed: &CompilationUnitTypes,
        ty: UnitTypeId,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(UnitTypeKind::Nullable(inner)) = typed.types().get(ty) else {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        };
        // MoveOnly 的 `V?` 与程序其他位置共用普通可空布局；Map 结果布局只留给 Copyable 查询，
        // 以及普通布局不登记的值（如 channel 端点）。
        if typed.copyability(*inner) == Copyability::MoveOnly
            && (is_inline_nullable_inner(typed, *inner)
                || is_supported_nullable_inner(typed, *inner))
        {
            return Ok(());
        }
        // A Map producer must use the existing String? niche ABI of the Unit.
        if !matches!(
            typed.types().get(*inner),
            Some(
                UnitTypeKind::Builtin(BuiltinType::String)
                    | UnitTypeKind::Intrinsic {
                        constructor: IntrinsicTypeConstructor::Map
                            | IntrinsicTypeConstructor::MutableMap,
                        ..
                    }
            )
        ) {
            self.map_result_types.insert(ty);
        }
        Ok(())
    }

    pub(in crate::ssa) fn intern_map_result(
        &mut self,
        module: &mut Module,
        typed: &CompilationUnitTypes,
        ty: UnitTypeId,
        span: Span,
    ) -> Result<SsaTypeId, LoweringError> {
        self.reserve_map_result(typed, ty, span)?;
        self.intern(module, typed, ty, span)
    }

    pub(super) fn intern_reserved_map_result(
        &mut self,
        module: &mut Module,
        typed: &CompilationUnitTypes,
        ty: UnitTypeId,
        inner: UnitTypeId,
        span: Span,
    ) -> Result<SsaTypeId, LoweringError> {
        let inner = self.intern_inner(module, typed, inner, span)?;
        let result = if matches!(
            module.type_kind(inner),
            Some(SsaTypeKind::HeapOwner { .. } | SsaTypeKind::SharedOwner { .. })
        ) {
            module.add_nullable_handle_type(inner)
        } else {
            module.add_map_result_type(inner)
        }
        .map_err(|_| lowering_error(LoweringErrorKind::UnsupportedNode, span))?;
        // 递归的 `V` 已经登记过同一结果；其他布局仍判为身份冲突。
        self.record_type_identity(ty, result, span)
    }

    pub(super) fn intern_map(
        &mut self,
        module: &mut Module,
        typed: &CompilationUnitTypes,
        constructor: IntrinsicTypeConstructor,
        arguments: &[UnitTypeId],
        span: Span,
    ) -> Result<SsaTypeId, LoweringError> {
        let [key, val] = arguments else {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        };
        if is_floating_map_key(typed, *key) {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        let kind = match constructor {
            IntrinsicTypeConstructor::Map => crate::ssa::model::MapContainerKind::Map,
            IntrinsicTypeConstructor::MutableMap => crate::ssa::model::MapContainerKind::MutableMap,
            _ => return Err(lowering_error(LoweringErrorKind::MissingFact, span)),
        };
        let nullable_value = matches!(typed.types().get(*val), Some(UnitTypeKind::Nullable(_)));
        let nullable_string = crate::ssa::lowering_support::is_nullable_string(typed, *val);
        let key = self.intern_inner(module, typed, *key, span)?;
        let val = self.intern_inner(module, typed, *val, span)?;
        // The existing String? layout keeps the String owner inline with its
        // data-pointer niche; using a nullable handle would change slot/drop ABI.
        if nullable_string
            && !matches!(module.type_kind(val),
                Some(SsaTypeKind::InlineNullable { inner, niche: true })
                    if matches!(module.type_kind(*inner), Some(SsaTypeKind::StringOwner)))
        {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        }
        if nullable_value
            && !nullable_string
            && !matches!(
                module.type_kind(val),
                Some(SsaTypeKind::NullableHandle { .. })
            )
        {
            // A scalar slot uses the Unit's existing nullable type, including a registered
            // query result when a different Map with a non-nullable value uses the same type.
            let scalar = module
                .nullable_inner(val)
                .and_then(|inner| module.type_kind(inner));
            if !matches!(
                scalar,
                Some(
                    SsaTypeKind::Boolean
                        | SsaTypeKind::Char
                        | SsaTypeKind::Integer { .. }
                        | SsaTypeKind::Float32
                        | SsaTypeKind::Float64
                )
            ) {
                return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
            }
        }
        let storage = module
            .add_map_container_type(kind, key, val)
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
        // Intrinsic container storage has no source declaration of its own.
        module.set_type_origin(
            storage,
            TypeOrigin {
                primary: span,
                declaration: span,
            },
        );
        Ok(storage)
    }
}
