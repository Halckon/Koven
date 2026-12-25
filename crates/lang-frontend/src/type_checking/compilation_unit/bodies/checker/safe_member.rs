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
    name_resolution::{Namespace, SourceUnitId, SymbolKind, UnitReferenceTarget},
    parser::Expression,
    source::Span,
    type_checking::{
        BuiltinType, Copyability, TypeCheckingError, UnitExpressionId, UnitSafeMemberDescriptor,
        UnitSafeSizeDescriptor, UnitSafeSizeKind, UnitTypeId, UnitTypeKind,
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

    /// SPEC-1405 / SPEC-1407：顺序容器与 `Map` 的 `r?.size`、`String` 的 `r?.length`、
    /// 以及 `IntRange`/`LongRange` 的 `r?.size`。
    pub(super) fn check_safe_size(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        receiver: ExpressionId,
        receiver_type: UnitTypeId,
        name_span: Span,
    ) -> Result<Option<UnitTypeId>, CompilationUnitTypeError> {
        let name = self
            .sources
            .slice(name_span)
            .map_err(TypeCheckingError::from)?;
        let inner = match self.signatures.types().get(receiver_type) {
            Some(UnitTypeKind::Nullable(inner)) => *inner,
            _ => receiver_type,
        };
        let (kind, scalar_ty) = match name {
            "size" => {
                if let Some((container, _)) = self.container_parts(inner) {
                    (UnitSafeSizeKind::Container(container), BuiltinType::Int)
                } else if self.map_parts(inner).is_some() {
                    (UnitSafeSizeKind::Map, BuiltinType::Int)
                } else if self.is_builtin(inner, BuiltinType::IntRange) {
                    (
                        UnitSafeSizeKind::IntegerRange(BuiltinType::IntRange),
                        BuiltinType::Int,
                    )
                } else if self.is_builtin(inner, BuiltinType::LongRange) {
                    (
                        UnitSafeSizeKind::IntegerRange(BuiltinType::LongRange),
                        BuiltinType::Long,
                    )
                } else {
                    return Ok(None);
                }
            }
            "length" if self.is_builtin(inner, BuiltinType::String) => {
                (UnitSafeSizeKind::StringLength, BuiltinType::Int)
            }
            _ => return Ok(None),
        };
        if matches!(
            kind,
            UnitSafeSizeKind::StringLength | UnitSafeSizeKind::IntegerRange(_)
        ) && self.yields_to_builtin_extension(source, receiver, receiver_type, name_span)?
        {
            return Ok(None);
        }
        Ok(Some(self.record_safe_size(
            source,
            expression,
            receiver,
            kind,
            receiver_type,
            inner,
            scalar_ty,
        )))
    }

    /// SPEC-1407：`String?.isEmpty()`（含非空 `String?.isEmpty()`），结果为 `Boolean?`。
    pub(super) fn check_safe_string_is_empty(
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
            != "isEmpty"
        {
            return Ok(None);
        }
        let inner = match self.signatures.types().get(receiver_type) {
            Some(UnitTypeKind::Nullable(inner)) => *inner,
            _ => receiver_type,
        };
        if !self.is_builtin(inner, BuiltinType::String)
            || self.yields_to_builtin_extension(source, receiver, receiver_type, name_span)?
        {
            return Ok(None);
        }
        Ok(Some(self.record_safe_size(
            source,
            expression,
            receiver,
            UnitSafeSizeKind::StringIsEmpty,
            receiver_type,
            inner,
            BuiltinType::Boolean,
        )))
    }

    /// SPEC-1326：内建安全成员只为局部变量与形参发布借用事实；临时值、元素、字段（含隐式
    /// `this`）与已收窄的变量改由 `koven.builtin` 的同名可信扩展承接，与 `s?.byteLength()`
    /// 走同一条安全调用路径。宿主没有装载该标准源时仍保留内建结果。
    fn yields_to_builtin_extension(
        &self,
        source: SourceUnitId,
        receiver: ExpressionId,
        receiver_type: UnitTypeId,
        name_span: Span,
    ) -> Result<bool, CompilationUnitTypeError> {
        if self.is_unnarrowed_binding(source, receiver, receiver_type)? {
            return Ok(false);
        }
        let name = self
            .sources
            .slice(name_span)
            .map_err(TypeCheckingError::from)?;
        Ok(self
            .indexes
            .builtin_members
            .iter()
            .any(|id| self.names.index().declarations()[id.index()].name() == name))
    }

    /// 是否为直接读取的局部变量、形参或常量，且当前类型仍是声明类型。
    fn is_unnarrowed_binding(
        &self,
        source: SourceUnitId,
        mut receiver: ExpressionId,
        receiver_type: UnitTypeId,
    ) -> Result<bool, CompilationUnitTypeError> {
        let expressions = self.file(source).ast().expressions();
        let span = loop {
            let node = expressions.get(receiver).map_err(TypeCheckingError::from)?;
            match node.payload() {
                Expression::Group { expression } => receiver = *expression,
                Expression::Name => break node.span(),
                _ => return Ok(false),
            }
        };
        let Some(UnitReferenceTarget::Symbol(symbol)) =
            self.reference(source, span, Namespace::Value)
        else {
            return Ok(true);
        };
        let is_field = self.names.source_units()[symbol.source_unit().index()]
            .resolution()
            .symbols()
            .get(symbol.symbol().index())
            .is_some_and(|symbol| symbol.kind() == SymbolKind::Field);
        let declared = self
            .parts
            .symbol_types
            .get(symbol)
            .copied()
            .or_else(|| self.signatures.symbol_type(*symbol));
        Ok(!is_field && declared == Some(receiver_type))
    }

    #[allow(clippy::too_many_arguments)]
    fn record_safe_size(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        receiver: ExpressionId,
        kind: UnitSafeSizeKind,
        receiver_type: UnitTypeId,
        inner_type: UnitTypeId,
        scalar: BuiltinType,
    ) -> UnitTypeId {
        let scalar_ty = self.builtin(scalar);
        let result_type = self
            .signatures
            .types_mut()
            .intern(UnitTypeKind::Nullable(scalar_ty));
        let descriptor = UnitSafeSizeDescriptor {
            expression: UnitExpressionId::new(source, expression),
            receiver: UnitExpressionId::new(source, receiver),
            kind,
            receiver_type,
            inner_type,
            result_type,
        };
        let facts = &mut self.parts.nullable.safe_sizes;
        facts.retain(|fact| fact.expression() != descriptor.expression());
        facts.push(descriptor);
        facts.sort_by_key(|fact| fact.expression());
        result_type
    }
}
