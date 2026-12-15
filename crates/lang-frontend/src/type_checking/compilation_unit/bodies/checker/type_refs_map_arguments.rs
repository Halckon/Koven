//! SPEC-0197 `Map<K, V>` / `MutableMap<K, V>` 类型实参约束：键须 Hashable，值须可结构化存储。

use crate::{
    diagnostic::codes,
    name_resolution::SourceUnitId,
    parser::TypePathSegment,
    type_checking::{CompilationUnitTypeError, TypeCheckingError, UnitTypeId},
};

use super::BodyChecker;

impl BodyChecker<'_> {
    /// 校验 Map 的键/值类型实参；不合法时已发出诊断（错误类型实参不再重复报告）。
    pub(super) fn map_type_arguments_valid(
        &mut self,
        source: SourceUnitId,
        segment: &TypePathSegment,
        key: UnitTypeId,
        val: UnitTypeId,
    ) -> Result<bool, CompilationUnitTypeError> {
        if self.is_error(key) || self.is_error(val) {
            return Ok(false);
        }
        if !self.is_hashable_type(key)
            && !self.unbound_intrinsic_argument_head(source, Some(segment.arguments[0]), key)?
        {
            let primary = self
                .file(source)
                .ast()
                .type_refs()
                .get(segment.arguments[0])
                .map_err(TypeCheckingError::from)?
                .span();
            self.emit(
                codes::HASHABLE_TYPE_ARGUMENT_BOUND,
                "Map key type must be Hashable",
                primary,
            )?;
            return Ok(false);
        }
        if !self.could_be_structurally_storable_type(val) {
            let primary = self
                .file(source)
                .ast()
                .type_refs()
                .get(segment.arguments[1])
                .map_err(TypeCheckingError::from)?
                .span();
            self.emit(
                codes::INVALID_CONTAINER_ELEMENT,
                "container value type is not structurally storable",
                primary,
            )?;
            return Ok(false);
        }
        Ok(true)
    }
}
