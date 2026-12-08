//! Compilation-unit compiler-bound 整数操作。

use crate::type_checking::integer::{IntegerOperationKind, integer_member};
use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    name_resolution::SourceUnitId,
    parser::{CallArgument, Expression},
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypeError, ExpressionCategory, TypeCheckingError,
        UnitExpressionId, UnitFunctionParameterType, UnitIntegerOperationDescriptor, UnitTypeId,
        UnitTypeKind,
        argument_mapping::{MappedParameter, map_arguments},
    },
};

use super::{BodyChecker, ExpressionCheck, while_flow::PendingControlSite};

impl BodyChecker<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_integer_operation_call(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        call_span: Span,
        callee: ExpressionId,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        let Expression::Member {
            receiver,
            name_span,
            safe,
            ..
        } = self
            .file(source)
            .ast()
            .expressions()
            .get(callee)
            .map_err(TypeCheckingError::from)?
            .payload()
            .clone()
        else {
            return Ok(None);
        };
        if safe {
            return Ok(None);
        }
        let member = self
            .sources
            .slice(name_span)
            .map_err(TypeCheckingError::from)?;
        let Some((operation_kind, target_builtin)) = integer_member(member) else {
            return Ok(None);
        };
        if self.is_resolved_package_receiver(source, receiver)? {
            return Ok(None);
        }
        let deferred = self.deferred_facts.len();
        let receiver_result = self.check_expression(source, receiver, None, None, return_type)?;
        let receiver_exits = self.has_pending_expression_exit(source, receiver, receiver_result)?;
        let expression_site =
            PendingControlSite::Expression(UnitExpressionId::new(source, expression));
        if !matches!(
            self.signatures.types().get(receiver_result.ty),
            Some(UnitTypeKind::Builtin(
                BuiltinType::Byte
                    | BuiltinType::Short
                    | BuiltinType::Int
                    | BuiltinType::Long
                    | BuiltinType::UByte
                    | BuiltinType::UShort
                    | BuiltinType::UInt
                    | BuiltinType::ULong
            ))
        ) {
            if matches!(
                self.signatures.types().get(receiver_result.ty),
                Some(
                    UnitTypeKind::Builtin(_)
                        | UnitTypeKind::Intrinsic { .. }
                        | UnitTypeKind::Nullable(_)
                )
            ) {
                self.emit(
                    codes::UNRESOLVED_NAME,
                    &format!("receiver has no {member} member"),
                    name_span,
                )?;
                self.check_loop_paths(receiver_result.falls_through, receiver_exits, |checker| {
                    checker.check_call_arguments_without_expected(source, arguments, return_type)
                })?;
                self.note_pending_exit(expression_site, receiver_exits);
                return Ok(Some(ExpressionCheck {
                    ty: self.error_type(),
                    falls_through: receiver_result.falls_through,
                }));
            }
            return Ok(None);
        }
        self.note_pending_exit(expression_site, receiver_exits);
        if !type_arguments.is_empty() {
            self.emit(
                codes::TYPE_ARGUMENT_ARITY,
                &format!("integer {member} accepts no type arguments"),
                name_span,
            )?;
            self.check_loop_paths(receiver_result.falls_through, receiver_exits, |checker| {
                checker.check_call_arguments_without_expected(source, arguments, return_type)
            })?;
            return Ok(Some(ExpressionCheck {
                ty: self.error_type(),
                falls_through: receiver_result.falls_through,
            }));
        }
        let parameters = Vec::<MappedParameter<UnitTypeId>>::new();
        match map_arguments(self.sources, &parameters, arguments, call_span, |_| {
            Ok(false)
        })? {
            Ok(_) => {}
            Err(error) => {
                self.emit_mapping_error(error)?;
                self.check_loop_paths(receiver_result.falls_through, receiver_exits, |checker| {
                    checker.check_call_arguments_without_expected(source, arguments, return_type)
                })?;
                return Ok(Some(ExpressionCheck {
                    ty: self.error_type(),
                    falls_through: receiver_result.falls_through,
                }));
            }
        }
        let target_type = target_builtin.map_or(receiver_result.ty, |target| self.builtin(target));
        let result_type = if operation_kind == IntegerOperationKind::ConvertOrNull {
            self.signatures
                .types_mut()
                .intern(UnitTypeKind::Nullable(target_type))
        } else {
            target_type
        };
        let expression = UnitExpressionId::new(source, expression);
        if self.has_pending_storage_value_since(deferred)
            || self.storage_value_is_pending(UnitExpressionId::new(source, receiver))
        {
            self.note_pending_storage_value(expression, result_type);
            return Ok(Some(ExpressionCheck {
                ty: result_type,
                falls_through: receiver_result.falls_through,
            }));
        }
        let function = self.signatures.types_mut().intern(UnitTypeKind::Function {
            move_only: false,
            parameters: Vec::<UnitFunctionParameterType>::new(),
            return_type: result_type,
        });
        self.record_expression(source, callee, function);
        self.parts.expression_categories.insert(
            UnitExpressionId::new(source, callee),
            ExpressionCategory::Temporary,
        );
        self.parts
            .integer_operations
            .push(UnitIntegerOperationDescriptor::new(
                expression,
                UnitExpressionId::new(source, receiver),
                receiver_result.ty,
                result_type,
                operation_kind,
            ));
        Ok(Some(ExpressionCheck {
            ty: result_type,
            falls_through: receiver_result.falls_through,
        }))
    }
}
