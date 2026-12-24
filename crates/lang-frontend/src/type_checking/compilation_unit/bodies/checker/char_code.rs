//! SPEC-0883：Char 码点的两种专用拼写（Guide 04 v0.60）。
//!
//! `c.code`（Char→Int）与 `Char(code)`（Int→Char，代理区或越界 Abort）复用编译器绑定的转换身份
//! `CheckedConvert`；成员调用闸门不承认这两组 receiver/目标，只有本模块的语法入口发布事实。

use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    name_resolution::{Namespace, SourceUnitId, UnitReferenceTarget},
    parser::{CallArgument, Expression},
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypeError, ExpressionCategory, ExternalTypeBinding,
        IntegerOperationKind, ParameterMode, TypeCheckingError, UnitExpressionId,
        UnitFunctionParameterType, UnitIntegerOperationDescriptor, UnitTypeId, UnitTypeKind,
    },
};

use super::{BodyChecker, ExpressionCheck};

impl BodyChecker<'_> {
    /// `c.code` 与 `c?.code`：receiver 为 `Char`（或安全访问下的 `Char?`）时发布 Char→Int 转换。
    pub(super) fn char_code_member(
        &mut self,
        expression: UnitExpressionId,
        receiver: UnitExpressionId,
        receiver_type: UnitTypeId,
        name_span: Span,
        safe: bool,
        receiver_pending: bool,
    ) -> Result<Option<UnitTypeId>, CompilationUnitTypeError> {
        if receiver_pending
            || self
                .sources
                .slice(name_span)
                .map_err(TypeCheckingError::from)?
                != "code"
        {
            return Ok(None);
        }
        let is_char = match self.signatures.types().get(receiver_type) {
            Some(UnitTypeKind::Builtin(BuiltinType::Char)) => true,
            Some(UnitTypeKind::Nullable(inner)) if safe => {
                self.signatures.types().get(*inner)
                    == Some(&UnitTypeKind::Builtin(BuiltinType::Char))
            }
            _ => false,
        };
        if !is_char {
            return Ok(None);
        }
        let int_ty = self.builtin(BuiltinType::Int);
        let result = if safe {
            self.signatures
                .types_mut()
                .intern(UnitTypeKind::Nullable(int_ty))
        } else {
            int_ty
        };
        self.publish_code_point(expression, receiver, receiver_type, result, safe);
        Ok(Some(result))
    }

    /// `Char(code)`：callee 必须是绑定为 builtin `Char` 的类型名，恰好一个普通实参。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_char_construction(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        callee: ExpressionId,
        callee_span: Span,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        let callee_node = self
            .file(source)
            .ast()
            .expressions()
            .get(callee)
            .map_err(TypeCheckingError::from)?;
        let is_char = matches!(callee_node.payload(), Expression::Name)
            && matches!(
                self.reference(source, callee_span, Namespace::Type),
                Some(UnitReferenceTarget::External(external))
                    if matches!(
                        self.environment.binding(*external),
                        Some(ExternalTypeBinding::Builtin(BuiltinType::Char))
                    )
            );
        let [argument] = arguments else {
            return Ok(None);
        };
        if !is_char
            || !type_arguments.is_empty()
            || argument.named_prefix.is_some()
            || argument.mode_marker.is_some()
        {
            return Ok(None);
        }
        let code = self.builtin(BuiltinType::Int);
        let checked =
            self.check_expression(source, argument.value, Some(code), None, return_type)?;
        if self.is_error(checked.ty) {
            return Ok(Some(checked));
        }
        if !self.assignable(checked.ty, code) {
            let primary = self
                .file(source)
                .ast()
                .expressions()
                .get(argument.value)
                .map_err(TypeCheckingError::from)?
                .span();
            self.emit(
                codes::TYPE_MISMATCH,
                "expression type does not match the expected type",
                primary,
            )?;
            return Ok(Some(ExpressionCheck {
                ty: self.error_type(),
                falls_through: checked.falls_through,
            }));
        }
        let result = self.builtin(BuiltinType::Char);
        let function = self.signatures.types_mut().intern(UnitTypeKind::Function {
            move_only: false,
            parameters: vec![UnitFunctionParameterType::new(ParameterMode::Value, code)],
            return_type: result,
        });
        self.record_expression(source, callee, function);
        self.parts.expression_categories.insert(
            UnitExpressionId::new(source, callee),
            ExpressionCategory::Temporary,
        );
        self.publish_code_point(
            UnitExpressionId::new(source, expression),
            UnitExpressionId::new(source, argument.value),
            code,
            result,
            false,
        );
        Ok(Some(ExpressionCheck {
            ty: result,
            falls_through: checked.falls_through,
        }))
    }

    fn publish_code_point(
        &mut self,
        expression: UnitExpressionId,
        receiver: UnitExpressionId,
        receiver_type: UnitTypeId,
        result_type: UnitTypeId,
        safe: bool,
    ) {
        self.parts
            .expression_categories
            .insert(expression, ExpressionCategory::Temporary);
        self.parts.integer_operations.push(
            UnitIntegerOperationDescriptor::new(
                expression,
                receiver,
                None,
                receiver_type,
                result_type,
                IntegerOperationKind::CheckedConvert,
            )
            .with_safe(safe),
        );
    }
}
