//! 同步作用域 Map 访问的预期 Borrow V callback 类型。
use super::super::{Checker, ExprCheck};
use crate::{
    ast::ExpressionId,
    parser::CallArgument,
    source::Span,
    type_checking::{
        BuiltinType, FunctionParameterType, MapWithValueDescriptor, ParameterMode,
        TypeCheckingError, TypeId, TypeKind,
    },
};
impl Checker<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_map_with_call(
        &mut self,
        expression: ExpressionId,
        receiver: ExpressionId,
        receiver_falls_through: bool,
        key_type: TypeId,
        value_type: TypeId,
        arguments: &[CallArgument],
        span: Span,
    ) -> Result<ExprCheck, TypeCheckingError> {
        let unit = self.builtin(BuiltinType::Unit);
        let action_type = self.types.intern(TypeKind::Function {
            move_only: false,
            parameters: vec![FunctionParameterType {
                mode: ParameterMode::Borrow,
                ty: value_type,
            }],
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
            return self.check_rejected_map_method_operands(
                expression,
                receiver,
                receiver_falls_through,
                arguments,
            );
        }
        let mut ordinary = receiver_falls_through;
        let mut reachable = self.pending_expression_exit(receiver, receiver_falls_through);
        for (argument, expected) in arguments.iter().zip([key_type, action_type]) {
            let result = self.check_operand_flow(
                argument.value,
                Some(expected),
                None,
                &mut ordinary,
                &mut reachable,
            )?;
            if !self.is_error(result.ty)
                && !self.is_deferred(result.ty)
                && !self.assignable(result.ty, expected)
            {
                self.mismatch(
                    self.ast().expressions().get(argument.value)?.span(),
                    None,
                    result.ty,
                    expected,
                )?;
            }
        }
        self.note_pending_exit(expression, reachable);
        self.map_descriptors
            .with_values
            .push(MapWithValueDescriptor::new(
                expression,
                receiver,
                arguments[0].value,
                arguments[1].value,
                key_type,
                value_type,
                action_type,
            ));
        Ok(ExprCheck {
            ty: self.builtin(BuiltinType::Boolean),
            falls_through: ordinary,
        })
    }
}
