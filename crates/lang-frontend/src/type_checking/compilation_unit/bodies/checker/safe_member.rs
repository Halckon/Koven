//! SPEC-0931：安全调用 `r?.field` 的定型（Guide 09 安全调用）。
//!
//! 只处理 nominal receiver 的字段读取：Copyable 字段得到可空结果并记录
//! [`UnitSafeMemberDescriptor`]；MoveOnly 字段需要条件借用结果，以 L0175 拒绝。
//! 不可空 receiver 按 Kotlin 准入（用户决定 2026-12-12），事实中 receiver 类型即 inner 类型。
//! 方法调用、Box/Rc 等其他 receiver 形态仍交给原有路径。
use std::collections::BTreeMap;

use crate::{
    ast::ExpressionId,
    diagnostic::codes,
    name_resolution::SourceUnitId,
    source::Span,
    type_checking::{
        Copyability, TypeCheckingError, UnitExpressionId, UnitSafeMemberDescriptor, UnitTypeId,
        UnitTypeKind,
    },
};

use super::{BodyChecker, CompilationUnitTypeError};

impl BodyChecker<'_> {
    /// 若 `receiver_type` 为 `T?` 或 `T`，且 T 声明了名为 `name_span` 的可访问字段，返回结果类型。
    /// 其他形态返回 `None`，由调用方继续原有成员解析。
    pub(super) fn check_safe_field(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        receiver: ExpressionId,
        receiver_type: UnitTypeId,
        name_span: Span,
    ) -> Result<Option<UnitTypeId>, CompilationUnitTypeError> {
        let inner = match self.signatures.types().get(receiver_type) {
            Some(UnitTypeKind::Nullable(inner)) => *inner,
            _ => receiver_type,
        };
        let Some((owner, arguments)) = self.nominal_instance(inner) else {
            return Ok(None);
        };
        let name = self
            .sources
            .slice(name_span)
            .map_err(TypeCheckingError::from)?;
        let Some(field) = owner
            .fields()
            .iter()
            .find(|field| field.name() == name)
            .cloned()
        else {
            return Ok(None);
        };
        if let Some((code, message)) =
            self.member_access_error(source, owner.declaration(), field.visibility())
        {
            self.emit_member_access_error(code, message, name_span, field.span())?;
            return Ok(Some(self.error_type()));
        }
        let substitutions = owner
            .type_parameters()
            .iter()
            .copied()
            .zip(arguments)
            .collect::<BTreeMap<_, _>>();
        let field_type = self.substitute_type(field.ty(), &substitutions)?;
        if self.copyability_of(field_type) != Copyability::Copyable {
            let span = self
                .file(source)
                .ast()
                .expressions()
                .get(expression)
                .map_err(TypeCheckingError::from)?
                .span();
            self.emit(
                codes::SAFE_MEMBER_MOVE_ONLY_FIELD,
                "safe member access cannot read a MoveOnly field; check the receiver for null first",
                span,
            )?;
            return Ok(Some(self.error_type()));
        }
        let result_type = match self.signatures.types().get(field_type) {
            Some(UnitTypeKind::Nullable(_)) => field_type,
            _ => self
                .signatures
                .types_mut()
                .intern(UnitTypeKind::Nullable(field_type)),
        };
        let descriptor = UnitSafeMemberDescriptor {
            expression: UnitExpressionId::new(source, expression),
            receiver: UnitExpressionId::new(source, receiver),
            field: field.symbol(),
            receiver_type,
            inner_type: inner,
            field_type,
            result_type,
        };
        let facts = &mut self.parts.nullable.safe_members;
        facts.retain(|fact| fact.expression() != descriptor.expression());
        facts.push(descriptor);
        facts.sort_by_key(|fact| fact.expression());
        Ok(Some(result_type))
    }

    /// SPEC-1301：顺序容器（`List`/`MutableList`/`Array`）与 `Map`/`MutableMap` 的 `r?.size`。
    pub(super) fn check_safe_size(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        receiver: ExpressionId,
        receiver_type: UnitTypeId,
        name_span: Span,
    ) -> Result<Option<UnitTypeId>, CompilationUnitTypeError> {
        if self
            .sources
            .slice(name_span)
            .map_err(TypeCheckingError::from)?
            != "size"
        {
            return Ok(None);
        }
        let inner = match self.signatures.types().get(receiver_type) {
            Some(UnitTypeKind::Nullable(inner)) => *inner,
            _ => receiver_type,
        };
        let kind = if let Some((container, _)) = self.container_parts(inner) {
            crate::type_checking::UnitSafeSizeKind::Container(container)
        } else if self.map_parts(inner).is_some() {
            crate::type_checking::UnitSafeSizeKind::Map
        } else {
            return Ok(None);
        };
        let int_ty = self.builtin(crate::type_checking::BuiltinType::Int);
        let result_type = self
            .signatures
            .types_mut()
            .intern(UnitTypeKind::Nullable(int_ty));
        let descriptor = crate::type_checking::UnitSafeSizeDescriptor {
            expression: UnitExpressionId::new(source, expression),
            receiver: UnitExpressionId::new(source, receiver),
            kind,
            receiver_type,
            inner_type: inner,
            result_type,
        };
        let facts = &mut self.parts.nullable.safe_sizes;
        facts.retain(|fact| fact.expression() != descriptor.expression());
        facts.push(descriptor);
        facts.sort_by_key(|fact| fact.expression());
        Ok(Some(result_type))
    }
}
