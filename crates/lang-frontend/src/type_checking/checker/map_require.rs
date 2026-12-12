//! 只读确定 Map 槽位查询的类型合同。
use super::super::{Checker, ExprCheck};
use crate::{
    ast::ExpressionId,
    parser::CallArgument,
    source::Span,
    type_checking::{ParameterMode, TypeCheckingError, TypeId, argument_mapping::MappedParameter},
};
impl Checker<'_> {
    pub(super) fn validate_map_arguments(
        &mut self,
        expected: &[(ParameterMode, TypeId)],
        arguments: &[CallArgument],
        call_span: Span,
    ) -> Result<bool, TypeCheckingError> {
        let parameters: Vec<_> = expected
            .iter()
            .map(|&(mode, ty)| MappedParameter {
                name: None,
                mode,
                ty,
                span: None,
            })
            .collect();
        match self.map_arguments(&parameters, arguments, call_span)? {
            Ok(_) => Ok(true),
            Err(error) => {
                self.emit_mapping_error(error)?;
                Ok(false)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_map_require_call(
        &mut self,
        call_expression: ExpressionId,
        receiver: ExpressionId,
        receiver_falls_through: bool,
        key_type: TypeId,
        value_type: TypeId,
        arguments: &[CallArgument],
        call_span: Span,
        marker_span: Span,
        source_span: Span,
    ) -> Result<ExprCheck, TypeCheckingError> {
        if !self.validate_map_arguments(
            &[(ParameterMode::Borrow, key_type)],
            arguments,
            call_span,
        )? {
            return self.check_rejected_map_method_operands(
                call_expression,
                receiver,
                receiver_falls_through,
                arguments,
            );
        }

        let arg = &arguments[0];
        let mut ordinary = receiver_falls_through;
        let mut reachable = self.pending_expression_exit(receiver, receiver_falls_through);
        let arg_result = self.check_operand_flow(
            arg.value,
            Some(key_type),
            None,
            &mut ordinary,
            &mut reachable,
        )?;
        self.note_pending_exit(call_expression, reachable);
        if !self.is_error(arg_result.ty)
            && !self.is_deferred(arg_result.ty)
            && !self.assignable(arg_result.ty, key_type)
        {
            self.mismatch(
                self.ast().expressions().get(arg.value)?.span(),
                None,
                arg_result.ty,
                key_type,
            )?;
        }

        self.map_descriptors
            .requires
            .push(crate::type_checking::MapRequireValueDescriptor::new(
                call_expression,
                receiver,
                arg.value,
                key_type,
                value_type,
                marker_span,
                source_span,
            ));
        Ok(ExprCheck {
            ty: value_type,
            falls_through: receiver_falls_through && arg_result.falls_through,
        })
    }
}
