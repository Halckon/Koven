//! SPEC-0197 compilation-unit 顺序容器变更方法类型事实。

#[path = "container_members.rs"]
mod container_members;

use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    name_resolution::SourceUnitId,
    parser::{CallArgument, Expression},
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypeError, ExpressionCategory, ParameterMode,
        SequentialContainerKind, TypeCheckingError, UnitContainerAppendDescriptor,
        UnitContainerClearDescriptor, UnitContainerInsertAtDescriptor,
        UnitContainerRemoveAtDescriptor, UnitContainerRemoveFirstDescriptor,
        UnitContainerRemoveLastDescriptor, UnitExpressionId, UnitFunctionParameterType, UnitTypeId,
        UnitTypeKind,
        argument_mapping::{MappedParameter, map_arguments},
    },
};

use super::{
    BodyChecker, ExpressionCheck, call_operand_flow::CallOperandFlow,
    while_flow::PendingControlSite,
};

impl BodyChecker<'_> {
    fn defer_mutable_list_mutation(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        operands: &[ExpressionId],
        deferred: usize,
        result_type: UnitTypeId,
    ) -> bool {
        // Operand checks may reuse an already-cached type without writing a deferred fact.
        let pending = self.has_unresolved_argument_facts_since(deferred)
            || operands.iter().any(|&operand| {
                let operand = UnitExpressionId::new(source, operand);
                self.storage_value_is_pending(operand)
                    || self
                        .parts
                        .expression_types
                        .get(&operand)
                        .is_some_and(|&ty| {
                            self.replacement_value_pending(operand, ty, self.deferred_facts.len())
                        })
            });
        if pending {
            self.note_pending_storage_value(UnitExpressionId::new(source, expression), result_type);
        }
        pending
    }

    fn check_receiver_recovery_arguments(
        &mut self,
        source: SourceUnitId,
        receiver: ExpressionId,
        receiver_result: ExpressionCheck,
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<(), CompilationUnitTypeError> {
        let exits = self.has_pending_expression_exit(source, receiver, receiver_result)?;
        self.check_loop_paths(receiver_result.falls_through, exits, |checker| {
            checker.check_call_arguments_without_expected(source, arguments, return_type)
        })
    }

    fn record_receiver_completion(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        receiver: ExpressionId,
        ty: UnitTypeId,
        falls_through: bool,
    ) -> Result<(), CompilationUnitTypeError> {
        let exits = self.has_pending_expression_exit(
            source,
            receiver,
            ExpressionCheck { ty, falls_through },
        )?;
        self.note_pending_exit(
            PendingControlSite::Expression(UnitExpressionId::new(source, expression)),
            exits,
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_mutable_list_method_call(
        &mut self,
        source: SourceUnitId,
        callee: ExpressionId,
        expected_name: &'static str,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<Option<(ExpressionId, UnitTypeId, UnitTypeId, bool)>, CompilationUnitTypeError>
    {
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
        if safe
            || self
                .sources
                .slice(name_span)
                .map_err(TypeCheckingError::from)?
                != expected_name
            || self.is_resolved_package_receiver(source, receiver)?
        {
            return Ok(None);
        }
        let receiver_result = self.check_expression(source, receiver, None, None, return_type)?;
        let Some((container, element_type)) = self.container_parts(receiver_result.ty) else {
            return Ok(None);
        };
        let rejection = if container != SequentialContainerKind::MutableList {
            Some((
                codes::INVALID_CONTAINER_MEMBER,
                format!("sequential container does not support '{expected_name}'"),
            ))
        } else if !type_arguments.is_empty() {
            Some((
                codes::TYPE_ARGUMENT_ARITY,
                format!("MutableList.{expected_name} accepts no type arguments"),
            ))
        } else {
            None
        };
        if let Some((code, message)) = rejection {
            self.emit(code, &message, name_span)?;
            self.check_receiver_recovery_arguments(
                source,
                receiver,
                receiver_result,
                arguments,
                return_type,
            )?;
            let err = self.error_type();
            return Ok(Some((receiver, err, err, receiver_result.falls_through)));
        }
        Ok(Some((
            receiver,
            receiver_result.ty,
            element_type,
            receiver_result.falls_through,
        )))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_container_append_call(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        call_span: Span,
        callee: ExpressionId,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        let deferred = self.deferred_facts.len();
        let Some((receiver, receiver_type, element_type, falls_through)) = self
            .prepare_mutable_list_method_call(
                source,
                callee,
                "add",
                type_arguments,
                arguments,
                return_type,
            )?
        else {
            return Ok(None);
        };
        if receiver_type == self.error_type() {
            return Ok(Some(ExpressionCheck {
                ty: self.error_type(),
                falls_through,
            }));
        }
        let parameters = [MappedParameter {
            name: None,
            mode: ParameterMode::Value,
            ty: element_type,
            span: None,
        }];
        match map_arguments(self.sources, &parameters, arguments, call_span, |_| {
            Ok(false)
        })? {
            Ok(_) => {}
            Err(error) => {
                self.emit_mapping_error(error)?;
                let recv = ExpressionCheck {
                    ty: receiver_type,
                    falls_through,
                };
                self.check_receiver_recovery_arguments(
                    source,
                    receiver,
                    recv,
                    arguments,
                    return_type,
                )?;
                return Ok(Some(ExpressionCheck {
                    ty: self.error_type(),
                    falls_through,
                }));
            }
        }
        let mut flow = CallOperandFlow::after_receiver(
            self,
            source,
            receiver,
            ExpressionCheck {
                ty: receiver_type,
                falls_through,
            },
        )?;
        let element_arg = &arguments[0];
        let element_result = flow.check(
            self,
            source,
            element_arg.value,
            Some(element_type),
            None,
            return_type,
        )?;
        if !self.is_error(element_result.ty)
            && !self.is_deferred(element_result.ty)
            && !self.assignable(element_result.ty, element_type)
            && !((self.contains_unresolved_call_type(element_result.ty)
                || self.contains_unresolved_call_type(element_type))
                && self.call_argument_could_match(element_result.ty, element_type, true))
        {
            let primary = self
                .file(source)
                .ast()
                .expressions()
                .get(element_arg.value)
                .map_err(TypeCheckingError::from)?
                .span();
            self.emit_maybe_label(
                codes::TYPE_MISMATCH,
                "expression type does not match the expected type",
                primary,
                None,
                format!(
                    "expected {}, found {}",
                    self.type_name(element_type),
                    self.type_name(element_result.ty)
                ),
            )?;
        }
        flow.record_completion(self, UnitExpressionId::new(source, expression));
        let unit_type = self.builtin(BuiltinType::Unit);
        let function = self.signatures.types_mut().intern(UnitTypeKind::Function {
            move_only: false,
            parameters: vec![UnitFunctionParameterType::new(
                ParameterMode::Value,
                element_type,
            )],
            return_type: unit_type,
        });
        self.record_expression(source, callee, function);
        self.parts.expression_categories.insert(
            UnitExpressionId::new(source, callee),
            ExpressionCategory::Temporary,
        );
        if !self.defer_mutable_list_mutation(
            source,
            expression,
            &[receiver, element_arg.value],
            deferred,
            unit_type,
        ) {
            self.parts
                .container_appends
                .push(UnitContainerAppendDescriptor::new(
                    UnitExpressionId::new(source, expression),
                    UnitExpressionId::new(source, receiver),
                    UnitExpressionId::new(source, element_arg.value),
                    receiver_type,
                    element_type,
                    unit_type,
                    call_span,
                ));
        }
        Ok(Some(ExpressionCheck {
            ty: unit_type,
            falls_through: flow.falls_through(),
        }))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_container_clear_call(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        call_span: Span,
        callee: ExpressionId,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        let deferred = self.deferred_facts.len();
        let Some((receiver, receiver_type, element_type, falls_through)) = self
            .prepare_mutable_list_method_call(
                source,
                callee,
                "clear",
                type_arguments,
                arguments,
                return_type,
            )?
        else {
            return Ok(None);
        };
        if receiver_type == self.error_type() {
            return Ok(Some(ExpressionCheck {
                ty: self.error_type(),
                falls_through,
            }));
        }
        let parameters: [MappedParameter<UnitTypeId>; 0] = [];
        match map_arguments(self.sources, &parameters, arguments, call_span, |_| {
            Ok(false)
        })? {
            Ok(_) => {}
            Err(error) => {
                self.emit_mapping_error(error)?;
                let recv = ExpressionCheck {
                    ty: receiver_type,
                    falls_through,
                };
                self.check_receiver_recovery_arguments(
                    source,
                    receiver,
                    recv,
                    arguments,
                    return_type,
                )?;
                return Ok(Some(ExpressionCheck {
                    ty: self.error_type(),
                    falls_through,
                }));
            }
        }
        self.record_receiver_completion(
            source,
            expression,
            receiver,
            receiver_type,
            falls_through,
        )?;
        let unit_type = self.builtin(BuiltinType::Unit);
        let function = self.signatures.types_mut().intern(UnitTypeKind::Function {
            move_only: false,
            parameters: Vec::new(),
            return_type: unit_type,
        });
        self.record_expression(source, callee, function);
        self.parts.expression_categories.insert(
            UnitExpressionId::new(source, callee),
            ExpressionCategory::Temporary,
        );
        if !self.defer_mutable_list_mutation(source, expression, &[receiver], deferred, unit_type) {
            self.parts
                .container_clears
                .push(UnitContainerClearDescriptor::new(
                    UnitExpressionId::new(source, expression),
                    UnitExpressionId::new(source, receiver),
                    receiver_type,
                    element_type,
                    unit_type,
                    call_span,
                ));
        }
        Ok(Some(ExpressionCheck {
            ty: unit_type,
            falls_through,
        }))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_container_remove_at_call(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        call_span: Span,
        callee: ExpressionId,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        let deferred = self.deferred_facts.len();
        let Some((receiver, receiver_type, element_type, falls_through)) = self
            .prepare_mutable_list_method_call(
                source,
                callee,
                "removeAt",
                type_arguments,
                arguments,
                return_type,
            )?
        else {
            return Ok(None);
        };
        if receiver_type == self.error_type() {
            return Ok(Some(ExpressionCheck {
                ty: self.error_type(),
                falls_through,
            }));
        }
        let int_type = self.builtin(BuiltinType::Int);
        let parameters = [MappedParameter {
            name: None,
            mode: ParameterMode::Value,
            ty: int_type,
            span: None,
        }];
        match map_arguments(self.sources, &parameters, arguments, call_span, |_| {
            Ok(false)
        })? {
            Ok(_) => {}
            Err(error) => {
                self.emit_mapping_error(error)?;
                let recv = ExpressionCheck {
                    ty: receiver_type,
                    falls_through,
                };
                self.check_receiver_recovery_arguments(
                    source,
                    receiver,
                    recv,
                    arguments,
                    return_type,
                )?;
                return Ok(Some(ExpressionCheck {
                    ty: self.error_type(),
                    falls_through,
                }));
            }
        }
        let mut flow = CallOperandFlow::after_receiver(
            self,
            source,
            receiver,
            ExpressionCheck {
                ty: receiver_type,
                falls_through,
            },
        )?;
        let index_arg = &arguments[0];
        let index_result = flow.check(
            self,
            source,
            index_arg.value,
            Some(int_type),
            None,
            return_type,
        )?;
        if !self.is_error(index_result.ty)
            && !self.is_deferred(index_result.ty)
            && !self.assignable(index_result.ty, int_type)
        {
            let primary = self
                .file(source)
                .ast()
                .expressions()
                .get(index_arg.value)
                .map_err(TypeCheckingError::from)?
                .span();
            self.emit_maybe_label(
                codes::TYPE_MISMATCH,
                "expression type does not match the expected type",
                primary,
                None,
                format!(
                    "expected {}, found {}",
                    self.type_name(int_type),
                    self.type_name(index_result.ty)
                ),
            )?;
        }
        flow.record_completion(self, UnitExpressionId::new(source, expression));
        let function = self.signatures.types_mut().intern(UnitTypeKind::Function {
            move_only: false,
            parameters: vec![UnitFunctionParameterType::new(
                ParameterMode::Value,
                int_type,
            )],
            return_type: element_type,
        });
        self.record_expression(source, callee, function);
        self.parts.expression_categories.insert(
            UnitExpressionId::new(source, callee),
            ExpressionCategory::Temporary,
        );
        if !self.defer_mutable_list_mutation(
            source,
            expression,
            &[receiver, index_arg.value],
            deferred,
            element_type,
        ) {
            self.parts
                .container_remove_ats
                .push(UnitContainerRemoveAtDescriptor::new(
                    UnitExpressionId::new(source, expression),
                    UnitExpressionId::new(source, receiver),
                    UnitExpressionId::new(source, index_arg.value),
                    receiver_type,
                    element_type,
                    element_type,
                    call_span,
                ));
        }
        Ok(Some(ExpressionCheck {
            ty: element_type,
            falls_through: flow.falls_through(),
        }))
    }

    #[allow(clippy::too_many_arguments)]
    fn check_container_endpoint_removal_call(
        &mut self,
        source: SourceUnitId,
        call_span: Span,
        callee: ExpressionId,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        return_type: UnitTypeId,
        expected_name: &'static str,
    ) -> Result<Option<(ExpressionId, UnitTypeId, UnitTypeId, bool)>, CompilationUnitTypeError>
    {
        let Some((receiver, receiver_type, element_type, falls_through)) = self
            .prepare_mutable_list_method_call(
                source,
                callee,
                expected_name,
                type_arguments,
                arguments,
                return_type,
            )?
        else {
            return Ok(None);
        };
        if receiver_type == self.error_type() {
            return Ok(Some((receiver, receiver_type, element_type, falls_through)));
        }
        let parameters: [MappedParameter<UnitTypeId>; 0] = [];
        match map_arguments(self.sources, &parameters, arguments, call_span, |_| {
            Ok(false)
        })? {
            Ok(_) => {}
            Err(error) => {
                self.emit_mapping_error(error)?;
                let recv = ExpressionCheck {
                    ty: receiver_type,
                    falls_through,
                };
                self.check_receiver_recovery_arguments(
                    source,
                    receiver,
                    recv,
                    arguments,
                    return_type,
                )?;
                let err = self.error_type();
                return Ok(Some((receiver, err, err, falls_through)));
            }
        }
        let function = self.signatures.types_mut().intern(UnitTypeKind::Function {
            move_only: false,
            parameters: Vec::new(),
            return_type: element_type,
        });
        self.record_expression(source, callee, function);
        self.parts.expression_categories.insert(
            UnitExpressionId::new(source, callee),
            ExpressionCategory::Temporary,
        );
        Ok(Some((receiver, receiver_type, element_type, falls_through)))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_container_remove_last_call(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        call_span: Span,
        callee: ExpressionId,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        let deferred = self.deferred_facts.len();
        let Some((receiver, container_ty, element_type, falls_through)) = self
            .check_container_endpoint_removal_call(
                source,
                call_span,
                callee,
                type_arguments,
                arguments,
                return_type,
                "removeLast",
            )?
        else {
            return Ok(None);
        };
        self.record_receiver_completion(source, expression, receiver, container_ty, falls_through)?;
        if element_type != self.error_type()
            && !self.defer_mutable_list_mutation(
                source,
                expression,
                &[receiver],
                deferred,
                element_type,
            )
        {
            self.parts
                .container_remove_lasts
                .push(UnitContainerRemoveLastDescriptor::new(
                    UnitExpressionId::new(source, expression),
                    UnitExpressionId::new(source, receiver),
                    container_ty,
                    element_type,
                    element_type,
                    call_span,
                ));
        }
        Ok(Some(ExpressionCheck {
            ty: element_type,
            falls_through,
        }))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_container_remove_first_call(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        call_span: Span,
        callee: ExpressionId,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        let deferred = self.deferred_facts.len();
        let Some((receiver, container_ty, element_type, falls_through)) = self
            .check_container_endpoint_removal_call(
                source,
                call_span,
                callee,
                type_arguments,
                arguments,
                return_type,
                "removeFirst",
            )?
        else {
            return Ok(None);
        };
        self.record_receiver_completion(source, expression, receiver, container_ty, falls_through)?;
        if element_type != self.error_type()
            && !self.defer_mutable_list_mutation(
                source,
                expression,
                &[receiver],
                deferred,
                element_type,
            )
        {
            self.parts
                .container_remove_firsts
                .push(UnitContainerRemoveFirstDescriptor::new(
                    UnitExpressionId::new(source, expression),
                    UnitExpressionId::new(source, receiver),
                    container_ty,
                    element_type,
                    element_type,
                    call_span,
                ));
        }
        Ok(Some(ExpressionCheck {
            ty: element_type,
            falls_through,
        }))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_container_insert_at_call(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        call_span: Span,
        callee: ExpressionId,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        let deferred = self.deferred_facts.len();
        let Some((receiver, receiver_type, element_type, falls_through)) = self
            .prepare_mutable_list_method_call(
                source,
                callee,
                "insertAt",
                type_arguments,
                arguments,
                return_type,
            )?
        else {
            return Ok(None);
        };
        if receiver_type == self.error_type() {
            return Ok(Some(ExpressionCheck {
                ty: self.error_type(),
                falls_through,
            }));
        }
        let int_type = self.builtin(BuiltinType::Int);
        let parameters = [
            MappedParameter {
                name: None,
                mode: ParameterMode::Value,
                ty: int_type,
                span: None,
            },
            MappedParameter {
                name: None,
                mode: ParameterMode::Value,
                ty: element_type,
                span: None,
            },
        ];
        match map_arguments(self.sources, &parameters, arguments, call_span, |_| {
            Ok(false)
        })? {
            Ok(_) => {}
            Err(error) => {
                self.emit_mapping_error(error)?;
                let recv = ExpressionCheck {
                    ty: receiver_type,
                    falls_through,
                };
                self.check_receiver_recovery_arguments(
                    source,
                    receiver,
                    recv,
                    arguments,
                    return_type,
                )?;
                return Ok(Some(ExpressionCheck {
                    ty: self.error_type(),
                    falls_through,
                }));
            }
        }
        let mut flow = CallOperandFlow::after_receiver(
            self,
            source,
            receiver,
            ExpressionCheck {
                ty: receiver_type,
                falls_through,
            },
        )?;
        let index_arg = &arguments[0];
        let index_result = flow.check(
            self,
            source,
            index_arg.value,
            Some(int_type),
            None,
            return_type,
        )?;
        if !self.is_error(index_result.ty)
            && !self.is_deferred(index_result.ty)
            && !self.assignable(index_result.ty, int_type)
        {
            let primary = self
                .file(source)
                .ast()
                .expressions()
                .get(index_arg.value)
                .map_err(TypeCheckingError::from)?
                .span();
            self.emit_maybe_label(
                codes::TYPE_MISMATCH,
                "expression type does not match the expected type",
                primary,
                None,
                format!(
                    "expected {}, found {}",
                    self.type_name(int_type),
                    self.type_name(index_result.ty)
                ),
            )?;
        }
        let element_arg = &arguments[1];
        let element_result = flow.check(
            self,
            source,
            element_arg.value,
            Some(element_type),
            None,
            return_type,
        )?;
        if !self.is_error(element_result.ty)
            && !self.is_deferred(element_result.ty)
            && !self.assignable(element_result.ty, element_type)
            && !((self.contains_unresolved_call_type(element_result.ty)
                || self.contains_unresolved_call_type(element_type))
                && self.call_argument_could_match(element_result.ty, element_type, true))
        {
            let primary = self
                .file(source)
                .ast()
                .expressions()
                .get(element_arg.value)
                .map_err(TypeCheckingError::from)?
                .span();
            self.emit_maybe_label(
                codes::TYPE_MISMATCH,
                "expression type does not match the expected type",
                primary,
                None,
                format!(
                    "expected {}, found {}",
                    self.type_name(element_type),
                    self.type_name(element_result.ty)
                ),
            )?;
        }
        flow.record_completion(self, UnitExpressionId::new(source, expression));
        let unit_type = self.builtin(BuiltinType::Unit);
        let function = self.signatures.types_mut().intern(UnitTypeKind::Function {
            move_only: false,
            parameters: vec![
                UnitFunctionParameterType::new(ParameterMode::Value, int_type),
                UnitFunctionParameterType::new(ParameterMode::Value, element_type),
            ],
            return_type: unit_type,
        });
        self.record_expression(source, callee, function);
        self.parts.expression_categories.insert(
            UnitExpressionId::new(source, callee),
            ExpressionCategory::Temporary,
        );
        if !self.defer_mutable_list_mutation(
            source,
            expression,
            &[receiver, index_arg.value, element_arg.value],
            deferred,
            unit_type,
        ) {
            self.parts
                .container_insert_ats
                .push(UnitContainerInsertAtDescriptor::new(
                    UnitExpressionId::new(source, expression),
                    UnitExpressionId::new(source, receiver),
                    UnitExpressionId::new(source, index_arg.value),
                    UnitExpressionId::new(source, element_arg.value),
                    receiver_type,
                    element_type,
                    unit_type,
                    call_span,
                ));
        }
        Ok(Some(ExpressionCheck {
            ty: unit_type,
            falls_through: flow.falls_through(),
        }))
    }
}
