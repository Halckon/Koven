//! source-qualified 确定 Map 槽位查询。
use super::super::{BodyChecker, ExpressionCheck, call_operand_flow::CallOperandFlow};
use crate::{
    ast::ExpressionId,
    diagnostic::codes,
    name_resolution::SourceUnitId,
    parser::CallArgument,
    source::Span,
    type_checking::{CompilationUnitTypeError, TypeCheckingError, UnitExpressionId, UnitTypeId},
};
impl BodyChecker<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_map_require_call(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        receiver: ExpressionId,
        receiver_result: ExpressionCheck,
        key_type: UnitTypeId,
        value_type: UnitTypeId,
        arguments: &[CallArgument],
        call_span: Span,
        marker_span: Span,
        source_span: Span,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        if arguments.len() != 1 {
            self.emit(
                codes::CALL_ARGUMENT_ARITY,
                "Map.requireValue expects exactly 1 argument",
                call_span,
            )?;
            return CallOperandFlow::check_rejected_after_receiver(
                self,
                source,
                expression,
                receiver,
                receiver_result,
                arguments,
                return_type,
            );
        }

        let mut flow = CallOperandFlow::after_receiver(self, source, receiver, receiver_result)?;
        let arg = &arguments[0];
        let arg_result = flow.check(self, source, arg.value, Some(key_type), None, return_type)?;
        if !self.is_error(arg_result.ty)
            && !self.is_deferred(arg_result.ty)
            && !self.assignable(arg_result.ty, key_type)
        {
            self.mismatch(
                self.file(source)
                    .ast()
                    .expressions()
                    .get(arg.value)
                    .map_err(TypeCheckingError::from)?
                    .span(),
                None,
                arg_result.ty,
                key_type,
            )?;
        }
        let expression_id = UnitExpressionId::new(source, expression);
        flow.record_completion(self, expression_id);

        self.parts.map_descriptors.requires.push(
            super::super::super::map::UnitMapRequireValueDescriptor::new(
                expression_id,
                UnitExpressionId::new(source, receiver),
                UnitExpressionId::new(source, arg.value),
                key_type,
                value_type,
                marker_span,
                source_span,
            ),
        );
        Ok(ExpressionCheck {
            ty: value_type,
            falls_through: flow.falls_through(),
        })
    }

    pub(super) fn map_write_has_pending_operands(
        &self,
        put: &super::super::super::map::UnitMapPutDescriptor,
        deferred: usize,
    ) -> bool {
        self.has_pending_storage_value_since(deferred)
            || [put.receiver(), put.key(), put.value()]
                .into_iter()
                .any(|operand| {
                    self.storage_value_is_pending(operand)
                        || self
                            .parts
                            .expression_types
                            .get(&operand)
                            .is_some_and(|&ty| self.contains_unresolved_call_type(ty))
                })
    }

    pub(super) fn mismatch(
        &mut self,
        primary: Span,
        expected_span: Option<Span>,
        actual: UnitTypeId,
        expected: UnitTypeId,
    ) -> Result<(), CompilationUnitTypeError> {
        if self.is_error(actual)
            || self.is_deferred(actual)
            || self.is_error(expected)
            || self.is_deferred(expected)
        {
            return Ok(());
        }
        self.emit_maybe_label(
            codes::TYPE_MISMATCH,
            "expression type does not match the expected type",
            primary,
            expected_span,
            format!(
                "expected {}, found {}",
                self.type_name(expected),
                self.type_name(actual)
            ),
        )
    }
}
