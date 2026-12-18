use lang_frontend::{
    source::Span,
    type_checking::{CompilationUnitTypes, IntrinsicTypeConstructor, UnitTypeId, UnitTypeKind},
};

use super::{UnitTypeLowering, is_floating_map_key, lowering_error};
use crate::ssa::{
    LoweringError, LoweringErrorKind,
    model::{Module, SsaTypeId, SsaTypeKind, TypeOrigin},
};

impl UnitTypeLowering {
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
