//! SPEC-0857 Map 中缀成员判定 `key in map` / `key !in map` 的类型检查。
use super::{BodyChecker, ExpressionCheck, UnitExpressionId};
use crate::{
    ast::ExpressionId,
    diagnostic::codes,
    name_resolution::SourceUnitId,
    parser::BinaryOperator,
    type_checking::{BuiltinType, CompilationUnitTypeError, TypeCheckingError},
};

impl BodyChecker<'_> {
    /// 右操作数是 Map 时检查键类型并登记 contains 描述符；顺序容器交给 SPEC-0973 的检查；
    /// 否则返回 `None`，交回普通的二元运算检查。
    pub(super) fn check_map_membership(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        operator: BinaryOperator,
        (left, left_result): (ExpressionId, ExpressionCheck),
        (right, right_result): (ExpressionId, ExpressionCheck),
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        if !matches!(operator, BinaryOperator::In | BinaryOperator::NotIn) {
            return Ok(None);
        }
        let Some((_, key_type, _)) = self.map_parts(right_result.ty) else {
            return self.check_sequential_membership(
                source,
                expression,
                (left, left_result),
                (right, right_result),
            );
        };
        if !self.is_error(left_result.ty)
            && !self.is_error(key_type)
            && !self.is_deferred(key_type)
            && !self.assignable(left_result.ty, key_type)
        {
            let key_span = self
                .file(source)
                .ast()
                .expressions()
                .get(left)
                .map_err(TypeCheckingError::from)?
                .span();
            self.emit(
                codes::TYPE_MISMATCH,
                "expression type does not match the expected type",
                key_span,
            )?;
        }
        use super::super::map::{UnitMapContainsDescriptor, UnitMapContainsForm};
        self.parts
            .map_descriptors
            .contains_calls
            .push(UnitMapContainsDescriptor::new(
                UnitExpressionId::new(source, expression),
                UnitExpressionId::new(source, right),
                UnitExpressionId::new(source, left),
                key_type,
                UnitMapContainsForm::Infix {
                    negated: operator == BinaryOperator::NotIn,
                },
            ));
        Ok(Some(ExpressionCheck {
            ty: self.builtin(BuiltinType::Boolean),
            falls_through: left_result.falls_through && right_result.falls_through,
        }))
    }
}
