//! 同步作用域 Map 访问的预期 Borrow V callback 类型。
use super::super::{BodyChecker, ExpressionCheck, call_operand_flow::CallOperandFlow};
use crate::{
    ast::ExpressionId,
    name_resolution::SourceUnitId,
    parser::CallArgument,
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypeError, MapWithValueDescriptor, ParameterMode,
        TypeCheckingError, UnitExpressionId, UnitFunctionParameterType, UnitTypeId, UnitTypeKind,
    },
};
impl BodyChecker<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_map_with_call(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        receiver: ExpressionId,
        receiver_result: ExpressionCheck,
        key_type: UnitTypeId,
        value_type: UnitTypeId,
        arguments: &[CallArgument],
        span: Span,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let unit = self.builtin(BuiltinType::Unit);
        let action_type = self.signatures.types_mut().intern(UnitTypeKind::Function {
            move_only: false,
            parameters: vec![UnitFunctionParameterType::new(
                ParameterMode::Borrow,
                value_type,
            )],
            return_type: unit,
        });
        if !self.validate_map_arguments(
            &[
                (ParameterMode::Borrow, key_type),
                (ParameterMode::Borrow, action_type),
            ],
            arguments,
            span,
        )? {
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
        for (argument, expected) in arguments.iter().zip([key_type, action_type]) {
            let result = flow.check(
                self,
                source,
                argument.value,
                Some(expected),
                None,
                return_type,
            )?;
            if !self.is_error(result.ty)
                && !self.is_deferred(result.ty)
                && !self.assignable(result.ty, expected)
            {
                self.mismatch(
                    self.file(source)
                        .ast()
                        .expressions()
                        .get(argument.value)
                        .map_err(TypeCheckingError::from)?
                        .span(),
                    None,
                    result.ty,
                    expected,
                )?;
            }
        }
        let expression_id = UnitExpressionId::new(source, expression);
        flow.record_completion(self, expression_id);
        self.parts
            .map_descriptors
            .with_values
            .push(MapWithValueDescriptor::new(
                expression_id,
                UnitExpressionId::new(source, receiver),
                UnitExpressionId::new(source, arguments[0].value),
                UnitExpressionId::new(source, arguments[1].value),
                key_type,
                value_type,
                action_type,
            ));
        Ok(ExpressionCheck {
            ty: self.builtin(BuiltinType::Boolean),
            falls_through: flow.falls_through(),
        })
    }
}
