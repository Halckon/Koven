//! SPEC-0197 compilation-unit postfix、cast 与 deferred reference traversal。

use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    name_resolution::SourceUnitId,
    source::Span,
    type_checking::{BuiltinType, DeferredReason, UnitExpressionId, UnitTypeId, UnitTypeKind},
};

use super::{
    BodyChecker, CompilationUnitTypeError, ExpressionCheck, while_flow::PendingControlSite,
};

impl BodyChecker<'_> {
    pub(super) fn check_super_member(
        &mut self,
        source: SourceUnitId,
        interface: TypeRefId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        self.resolve_static_body_type_ref(source, interface)?;
        Ok(ExpressionCheck {
            ty: if self.current_receiver.is_some_and(|ty| self.is_error(ty)) {
                self.error_type()
            } else {
                self.deferred_type(DeferredReason::MemberAccess)
            },
            falls_through: true,
        })
    }

    pub(super) fn check_non_null_assert(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        operand: ExpressionId,
        operator_span: Span,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let deferred = self.deferred_facts.len();
        let checked = self.check_expression(source, operand, None, None, return_type)?;
        let ty = match self.signatures.types().get(checked.ty) {
            Some(UnitTypeKind::Nullable(inner)) => {
                let inner = *inner;
                let expression = UnitExpressionId::new(source, expression);
                let operand_id = UnitExpressionId::new(source, operand);
                if self.storage_value_is_pending(operand_id)
                    || self.replacement_value_pending(operand_id, checked.ty, deferred)
                {
                    self.note_pending_storage_value(expression, inner);
                    return Ok(ExpressionCheck {
                        ty: inner,
                        falls_through: checked.falls_through,
                    });
                }
                let descriptor = crate::type_checking::UnitNonNullAssertionDescriptor {
                    expression,
                    operand: operand_id,
                    operator_span,
                    nullable_type: checked.ty,
                    inner_type: inner,
                    category: self.expression_category(source, operand),
                    source_category: self.non_null_assertion_source_category(source, operand)?,
                    copyability: self.copyability_of(inner),
                };
                let facts = &mut self.parts.nullable.non_null_assertions;
                facts.retain(|fact| fact.expression() != descriptor.expression());
                facts.push(descriptor);
                facts.sort_by_key(|fact| fact.expression());
                inner
            }
            Some(UnitTypeKind::Error) => self.error_type(),
            Some(UnitTypeKind::Deferred(_)) => self.deferred_type(DeferredReason::MemberAccess),
            _ => {
                self.emit(
                    codes::INVALID_OPERAND_TYPES,
                    "non-null assertion requires a nullable operand",
                    operator_span,
                )?;
                self.error_type()
            }
        };
        let non_bottom = !self.is_builtin(ty, BuiltinType::Nothing);
        let pending_exit =
            self.has_pending_expression_exit(source, operand, checked)? && non_bottom;
        self.note_pending_exit(
            PendingControlSite::Expression(UnitExpressionId::new(source, expression)),
            pending_exit,
        );
        Ok(ExpressionCheck {
            ty,
            falls_through: checked.falls_through && non_bottom,
        })
    }

    pub(super) fn check_cast(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        type_ref: TypeRefId,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let expression = self.check_expression(source, expression, None, None, return_type)?;
        self.resolve_body_type_ref(source, type_ref)?;
        Ok(ExpressionCheck {
            ty: self.deferred_type(DeferredReason::CastOrTypeTest),
            falls_through: expression.falls_through,
        })
    }

    pub(super) fn check_propagate(
        &mut self,
        source: SourceUnitId,
        value: ExpressionId,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let value = self.check_expression(source, value, None, None, return_type)?;
        Ok(ExpressionCheck {
            ty: self.deferred_type(DeferredReason::ErrorPropagation),
            falls_through: value.falls_through,
        })
    }

    pub(super) fn check_callable_reference(
        &mut self,
        source: SourceUnitId,
        receiver: Option<ExpressionId>,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let falls_through = match receiver {
            Some(receiver) => {
                self.check_expression(source, receiver, None, None, return_type)?
                    .falls_through
            }
            None => true,
        };
        Ok(ExpressionCheck {
            ty: self.deferred_type(DeferredReason::OverloadSelection),
            falls_through,
        })
    }
}
