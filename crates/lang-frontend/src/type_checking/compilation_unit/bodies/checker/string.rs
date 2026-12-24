//! Compilation-unit builtin String 显式复制。

use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    name_resolution::SourceUnitId,
    parser::{CallArgument, Expression},
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypeError, ExpressionCategory, TypeCheckingError,
        UnitExpressionId, UnitFunctionParameterType, UnitStringOperationDescriptor, UnitTypeId,
        UnitTypeKind,
        argument_mapping::{MappedParameter, map_arguments},
    },
};

use super::{BodyChecker, ExpressionCheck, while_flow::PendingControlSite};

impl BodyChecker<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_string_clone_call(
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
        if self
            .sources
            .slice(name_span)
            .map_err(TypeCheckingError::from)?
            != "clone"
            || self.is_resolved_package_receiver(source, receiver)?
        {
            return Ok(None);
        }
        let diagnostics = self.diagnostics.len();
        let deferred = self.deferred_facts.len();
        let receiver_result = self.check_expression(source, receiver, None, None, return_type)?;
        let receiver_exits = self.has_pending_expression_exit(source, receiver, receiver_result)?;
        let expression_site =
            PendingControlSite::Expression(UnitExpressionId::new(source, expression));
        let receiver_kind = self.signatures.types().get(receiver_result.ty).cloned();
        let string_inner = match receiver_kind {
            Some(UnitTypeKind::Builtin(BuiltinType::String)) => Some(receiver_result.ty),
            Some(UnitTypeKind::Nullable(inner))
                if safe
                    && matches!(
                        self.signatures.types().get(inner),
                        Some(UnitTypeKind::Builtin(BuiltinType::String))
                    ) =>
            {
                Some(inner)
            }
            _ => None,
        };
        let Some(string_inner) = string_inner else {
            if safe {
                return Ok(None);
            }
            // SPEC-0917：`Sender<T>.clone()` 是 channel 端点的内建成员，交给成员候选。
            let sender = matches!(
                receiver_kind,
                Some(UnitTypeKind::Intrinsic {
                    constructor: crate::type_checking::IntrinsicTypeConstructor::Sender,
                    ..
                })
            );
            if !sender
                && matches!(
                    receiver_kind,
                    Some(
                        UnitTypeKind::Builtin(_)
                            | UnitTypeKind::Intrinsic { .. }
                            | UnitTypeKind::Nullable(_)
                    )
                )
            {
                self.emit(
                    codes::UNRESOLVED_NAME,
                    "receiver has no clone member",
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
        };
        self.note_pending_exit(expression_site, receiver_exits);
        if !type_arguments.is_empty() {
            self.emit(
                codes::TYPE_ARGUMENT_ARITY,
                "String.clone accepts no type arguments",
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
        if self.diagnostics.len() != diagnostics {
            return Ok(Some(ExpressionCheck {
                ty: self.error_type(),
                falls_through: receiver_result.falls_through,
            }));
        }
        if self.has_pending_storage_value_since(deferred) {
            self.note_pending_storage_value(
                UnitExpressionId::new(source, expression),
                receiver_result.ty,
            );
            return Ok(Some(receiver_result));
        }
        let result_type = if safe {
            self.signatures
                .types_mut()
                .intern(UnitTypeKind::Nullable(string_inner))
        } else {
            string_inner
        };
        let function = self.signatures.types_mut().intern(UnitTypeKind::Function {
            move_only: false,
            parameters: Vec::<UnitFunctionParameterType>::new(),
            return_type: string_inner,
        });
        self.record_expression(source, callee, function);
        self.parts.expression_categories.insert(
            UnitExpressionId::new(source, callee),
            ExpressionCategory::Temporary,
        );
        let descriptor = if safe {
            UnitStringOperationDescriptor::new_safe(
                UnitExpressionId::new(source, expression),
                UnitExpressionId::new(source, receiver),
                receiver_result.ty,
                result_type,
            )
        } else {
            UnitStringOperationDescriptor::new(
                UnitExpressionId::new(source, expression),
                UnitExpressionId::new(source, receiver),
                receiver_result.ty,
            )
        };
        self.parts.string_operations.push(descriptor);
        Ok(Some(ExpressionCheck {
            ty: result_type,
            falls_through: receiver_result.falls_through,
        }))
    }
}
