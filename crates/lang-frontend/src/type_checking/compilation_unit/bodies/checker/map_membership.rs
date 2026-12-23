//! SPEC-0857 Map 中缀成员判定 `key in map` / `key !in map` 的类型检查。
use super::{BodyChecker, ExpressionCheck, UnitExpressionId};
use crate::{
    ast::ExpressionId,
    diagnostic::codes,
    name_resolution::SourceUnitId,
    parser::BinaryOperator,
    type_checking::{
        BuiltinType, CompilationUnitTypeError, Copyability, TypeCheckingError,
        UnitMapWhenMembershipDescriptor, UnitTypeId, UnitTypeKind, UnitWhenSelector,
    },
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
        self.check_map_membership_key(source, left, left_result.ty, key_type)?;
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

    fn check_map_membership_key(
        &mut self,
        source: SourceUnitId,
        key: ExpressionId,
        actual: UnitTypeId,
        expected: UnitTypeId,
    ) -> Result<bool, CompilationUnitTypeError> {
        if !self.is_error(actual)
            && !self.is_error(expected)
            && !self.is_deferred(expected)
            && !self.assignable(actual, expected)
        {
            let key_span = self
                .file(source)
                .ast()
                .expressions()
                .get(key)
                .map_err(TypeCheckingError::from)?
                .span();
            self.emit(
                codes::TYPE_MISMATCH,
                "expression type does not match the expected type",
                key_span,
            )?;
            return Ok(false);
        }
        Ok(true)
    }

    pub(super) fn check_map_when_membership(
        &mut self,
        source: SourceUnitId,
        selector: Option<UnitWhenSelector>,
        (subject, subject_type): (ExpressionId, UnitTypeId),
        (receiver, rhs): (ExpressionId, ExpressionCheck),
        negated: bool,
    ) -> Result<bool, CompilationUnitTypeError> {
        let Some((_, key_type, _)) = self.map_parts(rhs.ty) else {
            return Ok(true);
        };
        if !rhs.falls_through {
            return Ok(true);
        }
        let valid = self.check_map_membership_key(source, subject, subject_type, key_type)?;
        if valid
            && let Some(selector) = selector
            && self.body_path_reachable
            && subject_type == key_type
            && !matches!(
                self.signatures.types().get(key_type),
                Some(UnitTypeKind::Nullable(_))
            )
            && self.copyability_of(key_type) == Copyability::Copyable
            && self.is_hashable_type(key_type)
            && super::type_graph::ConcreteTypes::default()
                .is_concrete(self.signatures.types(), rhs.ty)?
        {
            self.parts.map_descriptors.when_memberships.insert(
                selector,
                UnitMapWhenMembershipDescriptor {
                    selector,
                    subject: UnitExpressionId::new(source, subject),
                    receiver: UnitExpressionId::new(source, receiver),
                    key_type,
                    map_type: rhs.ty,
                    negated,
                },
            );
        }
        Ok(valid)
    }
}
