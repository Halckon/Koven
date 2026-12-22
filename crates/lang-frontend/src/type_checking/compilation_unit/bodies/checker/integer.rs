//! Compilation-unit compiler-bound 整数操作。

use crate::type_checking::integer::{admits_numeric_operation, integer_member};
use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    name_resolution::SourceUnitId,
    parser::{CallArgument, Expression},
    source::Span,
    type_checking::{
        CompilationUnitTypeError, ExpressionCategory, IntegerOperationKind, ParameterMode,
        TypeCheckingError, UnitExpressionId, UnitFunctionParameterType,
        UnitIntegerOperationDescriptor, UnitTypeId, UnitTypeKind,
        argument_mapping::{MappedParameter, map_arguments},
    },
};

use super::{
    BodyChecker, ExpressionCheck, call_operand_flow::CallOperandFlow, calls::ArgumentCheckStart,
    while_flow::PendingControlSite,
};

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
        text_receiver_start: &mut Option<ArgumentCheckStart>,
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
        let member = self
            .sources
            .slice(name_span)
            .map_err(TypeCheckingError::from)?;
        let Some((operation_kind, target_builtin)) = integer_member(member) else {
            return Ok(None);
        };
        if safe && matches!(operation_kind, IntegerOperationKind::CheckedArithmetic(_)) {
            return Ok(None);
        }
        if self.is_resolved_package_receiver(source, receiver)? {
            return Ok(None);
        }
        let extension_start = self.argument_check_start();
        let deferred = self.deferred_facts.len();
        let receiver_result = self.check_expression(source, receiver, None, None, return_type)?;
        let effective_receiver_ty = if safe {
            match self.signatures.types().get(receiver_result.ty) {
                Some(UnitTypeKind::Nullable(inner)) => *inner,
                _ => receiver_result.ty,
            }
        } else {
            receiver_result.ty
        };
        // 成员优先：只有 receiver 没有该内建数值成员、且有可见可信扩展匹配时才交给普通解析
        // （SPEC-0966；如 String.checkedPlus）。Ordinary resolution reuses the cached receiver
        // and must see its diagnostics.
        if !matches!(
            self.signatures.types().get(effective_receiver_ty),
            Some(UnitTypeKind::Builtin(receiver))
                if admits_numeric_operation(*receiver, operation_kind, target_builtin)
        ) && self.has_trusted_extension(source, receiver_result.ty, name_span)?
        {
            *text_receiver_start = Some(extension_start);
            return Ok(None);
        }
        let receiver_exits = self.has_pending_expression_exit(source, receiver, receiver_result)?;
        let expression_site =
            PendingControlSite::Expression(UnitExpressionId::new(source, expression));
        if !matches!(
            self.signatures.types().get(effective_receiver_ty),
            Some(UnitTypeKind::Builtin(receiver))
                if admits_numeric_operation(*receiver, operation_kind, target_builtin)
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
        match map_arguments(
            self.sources,
            mapped_parameters,
            arguments,
            call_span,
            |_| Ok(false),
        )? {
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
        let expression = UnitExpressionId::new(source, expression);
        let argument = arguments
            .first()
            .map(|argument| UnitExpressionId::new(source, argument.value));
        let mut falls_through = receiver_result.falls_through;
        if let Some(operand) = argument {
            let mut flow =
                CallOperandFlow::after_receiver(self, source, receiver, receiver_result)?;
            let checked = flow.check(
                self,
                source,
                operand.expression(),
                Some(receiver_result.ty),
                None,
                return_type,
            )?;
            falls_through = flow.falls_through();
            flow.record_completion(self, expression);
            if !self.is_error(checked.ty)
                && !self.is_deferred(checked.ty)
                && !self.assignable(checked.ty, receiver_result.ty)
            {
                let primary = self
                    .file(source)
                    .ast()
                    .expressions()
                    .get(operand.expression())
                    .map_err(TypeCheckingError::from)?
                    .span();
                self.emit(
                    codes::TYPE_MISMATCH,
                    "expression type does not match the expected type",
                    primary,
                )?;
                return Ok(Some(ExpressionCheck {
                    ty: self.error_type(),
                    falls_through,
                }));
            }
            if self.is_error(checked.ty) {
                return Ok(Some(ExpressionCheck {
                    ty: self.error_type(),
                    falls_through,
                }));
            }
        }
        let target_type = target_builtin.map_or(effective_receiver_ty, |target| self.builtin(target));
        let result_type = if safe || operation_kind.has_nullable_result() {
            self.signatures
                .types_mut()
                .intern(UnitTypeKind::Nullable(target_type))
        } else {
            target_type
        };
        if self.has_pending_storage_value_since(deferred)
            || self.storage_value_is_pending(UnitExpressionId::new(source, receiver))
            || argument.is_some_and(|argument| self.storage_value_is_pending(argument))
        {
            self.note_pending_storage_value(expression, result_type);
            return Ok(Some(ExpressionCheck {
                ty: result_type,
                falls_through,
            }));
        }
        let function = self.signatures.types_mut().intern(UnitTypeKind::Function {
            move_only: false,
            parameters: mapped_parameters
                .iter()
                .map(|parameter| UnitFunctionParameterType::new(parameter.mode, parameter.ty))
                .collect(),
            return_type: result_type,
        });
        self.record_expression(source, callee, function);
        self.parts.expression_categories.insert(
            UnitExpressionId::new(source, callee),
            ExpressionCategory::Temporary,
        );
        self.parts
            .integer_operations
            .push(
                UnitIntegerOperationDescriptor::new(
                    expression,
                    UnitExpressionId::new(source, receiver),
                    argument,
                    receiver_result.ty,
                    result_type,
                    operation_kind,
                )
                .with_safe(safe),
            );
        Ok(Some(ExpressionCheck {
            ty: result_type,
            falls_through,
        }))
    }
}
