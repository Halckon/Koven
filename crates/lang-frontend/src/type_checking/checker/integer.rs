use crate::type_checking::integer::integer_member;
use crate::{
    ast::{ExpressionId, TypeRefId},
    parser::{CallArgument, Expression},
    source::Span,
    type_checking::{
        BuiltinType, ExpressionCategory, FunctionParameterType, IntegerOperationDescriptor,
        IntegerOperationKind, ParameterMode, TextExtensionKind, TypeKind,
        argument_mapping::MappedParameter,
    },
};

use super::{Checker, ExprCheck, TypeCheckingError};

impl Checker<'_> {
    pub(super) fn check_integer_operation_call(
        &mut self,
        expression: ExpressionId,
        call_span: Span,
        callee: ExpressionId,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
    ) -> Result<Option<ExprCheck>, TypeCheckingError> {
        let callee_node = self.ast().expressions().get(callee)?;
        let Expression::Member {
            receiver,
            name_span,
            safe,
            ..
        } = callee_node.payload().clone()
        else {
            return Ok(None);
        };
        if safe {
            return Ok(None);
        }
        let member = self.sources.slice(name_span)?;
        let Some((operation_kind, target_builtin)) = integer_member(member) else {
            return Ok(None);
        };
        let receiver_result = self.check_expression(receiver, None, None)?;
        // checkedPlus also names a trusted String extension resolved by ordinary calls.
        if TextExtensionKind::from_name(member).is_some()
            && matches!(
                self.kind(receiver_result.ty),
                TypeKind::Builtin(BuiltinType::String)
            )
        {
            return Ok(None);
        }
        let receiver_exits = self.pending_expression_exit(receiver, receiver_result.falls_through);
        if !matches!(
            self.kind(receiver_result.ty),
            TypeKind::Builtin(
                BuiltinType::Byte
                    | BuiltinType::Short
                    | BuiltinType::Int
                    | BuiltinType::Long
                    | BuiltinType::UByte
                    | BuiltinType::UShort
                    | BuiltinType::UInt
                    | BuiltinType::ULong
            )
        ) {
            if matches!(
                self.kind(receiver_result.ty),
                TypeKind::Builtin(_) | TypeKind::Intrinsic { .. } | TypeKind::Nullable(_)
            ) {
                self.emit(
                    self.unresolved_name_code,
                    &format!("receiver has no {member} member"),
                    name_span,
                )?;
                self.check_loop_paths(receiver_result.falls_through, receiver_exits, |checker| {
                    checker.check_construction_operands(arguments)
                })?;
                self.note_pending_exit(expression, receiver_exits);
                return Ok(Some(ExprCheck {
                    ty: self.error_type(),
                    falls_through: receiver_result.falls_through,
                }));
            }
            return Ok(None);
        }
        self.note_pending_exit(expression, receiver_exits);
        if !type_arguments.is_empty() {
            self.emit(
                self.type_argument_arity_code,
                &format!("integer {member} accepts no type arguments"),
                name_span,
            )?;
            self.check_loop_paths(receiver_result.falls_through, receiver_exits, |checker| {
                checker.check_construction_operands(arguments)
            })?;
            return Ok(Some(ExprCheck {
                ty: self.error_type(),
                falls_through: receiver_result.falls_through,
            }));
        }
        let parameters = [MappedParameter {
            name: Some("other".into()),
            mode: ParameterMode::Borrow,
            ty: receiver_result.ty,
            span: None,
        }];
        let mapped_parameters: &[_] =
            if matches!(operation_kind, IntegerOperationKind::CheckedArithmetic(_)) {
                &parameters
            } else {
                &[]
            };
        let mapping = self.map_arguments(mapped_parameters, arguments, call_span)?;
        if let Err(error) = mapping {
            self.emit_mapping_error(error)?;
            self.check_loop_paths(receiver_result.falls_through, receiver_exits, |checker| {
                checker.check_construction_operands(arguments)
            })?;
            return Ok(Some(ExprCheck {
                ty: self.error_type(),
                falls_through: receiver_result.falls_through,
            }));
        }
        let argument = arguments.first().map(|argument| argument.value);
        let mut falls_through = receiver_result.falls_through;
        if let Some(argument) = argument {
            let mut argument_exits = receiver_exits;
            let checked = self.check_operand_flow(
                argument,
                Some(receiver_result.ty),
                None,
                &mut falls_through,
                &mut argument_exits,
            )?;
            self.note_pending_exit(expression, argument_exits);
            if self.is_error(checked.ty) || !self.assignable(checked.ty, receiver_result.ty) {
                return Ok(Some(ExprCheck {
                    ty: self.error_type(),
                    falls_through,
                }));
            }
        }
        let target_type = target_builtin.map_or(receiver_result.ty, |target| self.builtin(target));
        let return_type = if operation_kind.has_nullable_result() {
            self.types.intern(TypeKind::Nullable(target_type))
        } else {
            target_type
        };
        let function = self.types.intern(TypeKind::Function {
            move_only: false,
            parameters: mapped_parameters
                .iter()
                .map(|parameter| FunctionParameterType {
                    mode: parameter.mode,
                    ty: parameter.ty,
                })
                .collect(),
            return_type,
        });
        self.set_expression(callee, function);
        self.set_expression_category(callee, ExpressionCategory::Temporary);
        self.integer_operations
            .push(IntegerOperationDescriptor::new(
                expression,
                receiver,
                argument,
                receiver_result.ty,
                return_type,
                operation_kind,
            ));
        Ok(Some(ExprCheck {
            ty: return_type,
            falls_through,
        }))
    }
}
