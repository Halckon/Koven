//! SPEC-0197 compilation-unit 顺序容器 index/place/member/assignment 类型事实。

use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    name_resolution::SourceUnitId,
    parser::{AssignmentOperator, CallArgument, Expression},
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypeError, ExpressionCategory, IntrinsicTypeConstructor,
        ParameterMode, SequentialContainerKind, TypeCheckingError, UnitContainerAppendDescriptor,
        UnitContainerClearDescriptor, UnitContainerInsertAtDescriptor,
        UnitContainerRemoveAtDescriptor, UnitContainerRemoveFirstDescriptor,
        UnitContainerRemoveLastDescriptor, UnitContainerSizeDescriptor, UnitExpressionId,
        UnitFunctionParameterType, UnitTypeId, UnitTypeKind,
        argument_mapping::{MappedParameter, map_arguments},
    },
};

use super::{BodyChecker, ExpressionCheck, call_operand_flow::CallOperandFlow};

type PreparedMutableListCall = (ExpressionId, UnitTypeId, UnitTypeId, bool, bool);

impl BodyChecker<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_container_assignment(
        &mut self,
        source: SourceUnitId,
        target: ExpressionId,
        operator: AssignmentOperator,
        operator_span: Span,
        value: ExpressionId,
        return_type: UnitTypeId,
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        let target_result = self.check_expression(source, target, None, None, return_type)?;
        let target_exits = self.has_pending_expression_exit(source, target, target_result)?;
        if let Some((container, element)) = self.sequential_element_contract(source, target) {
            let mut valid = container.elements_are_mutable();
            if !valid {
                self.emit(
                    codes::IMMUTABLE_CONTAINER_PLACE,
                    "List element place is read-only",
                    operator_span,
                )?;
            }
            let value_result =
                self.check_loop_paths(target_result.falls_through, target_exits, |checker| {
                    checker.check_expression(source, value, Some(element), None, return_type)
                })?;
            valid &= !self.is_error(value_result.ty) && !self.is_deferred(value_result.ty);
            if operator != AssignmentOperator::Assign && !self.is_numeric(element) {
                self.emit(
                    codes::INVALID_OPERAND_TYPES,
                    "compound element assignment requires a numeric element type",
                    operator_span,
                )?;
                valid = false;
            }
            return Ok(Some(ExpressionCheck {
                ty: if valid {
                    self.builtin(BuiltinType::Unit)
                } else {
                    self.error_type()
                },
                falls_through: target_result.falls_through && value_result.falls_through,
            }));
        }
        if self.is_read_only_container_size(source, target)? {
            let value_result =
                self.check_loop_paths(target_result.falls_through, target_exits, |checker| {
                    checker.check_expression(source, value, None, None, return_type)
                })?;
            self.emit(
                codes::IMMUTABLE_CONTAINER_PLACE,
                "sequential container size is read-only",
                operator_span,
            )?;
            return Ok(Some(ExpressionCheck {
                ty: self.error_type(),
                falls_through: target_result.falls_through && value_result.falls_through,
            }));
        }
        Ok(None)
    }

    pub(super) fn container_member_type(
        &mut self,
        expression: UnitExpressionId,
        receiver_expression: UnitExpressionId,
        receiver: UnitTypeId,
        name_span: Span,
        receiver_pending: bool,
    ) -> Result<Option<UnitTypeId>, CompilationUnitTypeError> {
        if let Some(result) =
            self.range_member_type(expression, receiver_expression, receiver, name_span)?
        {
            return Ok(Some(result));
        }
        let Some((container, element)) = self.container_parts(receiver) else {
            return Ok(None);
        };
        let name = self
            .sources
            .slice(name_span)
            .map_err(TypeCheckingError::from)?;
        if name == "size" {
            let result = self.builtin(BuiltinType::Int);
            if receiver_pending || self.contains_unresolved_call_type(receiver) {
                self.note_pending_storage_value(expression, result);
                return Ok(Some(result));
            }
            self.parts
                .container_sizes
                .push(UnitContainerSizeDescriptor::new(
                    expression,
                    receiver_expression,
                    container,
                    receiver,
                    element,
                    result,
                    self.file(expression.source_unit())
                        .ast()
                        .expressions()
                        .get(expression.expression())
                        .map_err(TypeCheckingError::from)?
                        .span(),
                ));
            return Ok(Some(result));
        }
        if matches!(name, "get" | "set") {
            self.emit(
                codes::INVALID_CONTAINER_MEMBER,
                "sequential container indexing is available only through []",
                name_span,
            )?;
            return Ok(Some(self.error_type()));
        }
        if name == "add" {
            if container == SequentialContainerKind::MutableList {
                self.emit(
                    codes::INVALID_CONTAINER_MEMBER,
                    "MutableList.add must be called as a method",
                    name_span,
                )?;
            } else {
                self.emit(
                    codes::INVALID_CONTAINER_MEMBER,
                    "sequential container does not support 'add'",
                    name_span,
                )?;
            }
            return Ok(Some(self.error_type()));
        }
        if matches!(
            name,
            "add" | "clear" | "removeAt" | "removeLast" | "removeFirst" | "insertAt"
        ) {
            if container == SequentialContainerKind::MutableList {
                self.emit(
                    codes::INVALID_CONTAINER_MEMBER,
                    &format!("MutableList.{name} must be called as a method"),
                    name_span,
                )?;
            } else {
                self.emit(
                    codes::INVALID_CONTAINER_MEMBER,
                    &format!("sequential container does not support '{name}'"),
                    name_span,
                )?;
            }
            return Ok(Some(self.error_type()));
        }
        Ok(None)
    }

    pub(super) fn is_inout_argument_syntax(
        &self,
        source: SourceUnitId,
        expression: ExpressionId,
    ) -> bool {
        let Ok(node) = self.file(source).ast().expressions().get(expression) else {
            return false;
        };
        match node.payload() {
            Expression::Index { .. } => true,
            Expression::Group { expression } => self.is_inout_argument_syntax(source, *expression),
            _ => self.is_syntactic_place(source, expression),
        }
    }

    pub(super) fn is_mutable_inout_place(
        &self,
        source: SourceUnitId,
        expression: ExpressionId,
    ) -> Result<bool, CompilationUnitTypeError> {
        if let Some((container, _)) = self.sequential_element_contract(source, expression) {
            return Ok(container.elements_are_mutable());
        }
        if self.is_read_only_container_size(source, expression)? {
            return Ok(false);
        }
        Ok(self.expression_category(source, expression)
            == crate::type_checking::ExpressionCategory::Place)
    }

    pub(super) fn is_read_only_container_size(
        &self,
        source: SourceUnitId,
        expression: ExpressionId,
    ) -> Result<bool, CompilationUnitTypeError> {
        let payload = self
            .file(source)
            .ast()
            .expressions()
            .get(expression)
            .map_err(TypeCheckingError::from)?
            .payload();
        if let Expression::Group { expression } = payload {
            return self.is_read_only_container_size(source, *expression);
        }
        let Expression::Member {
            receiver,
            name_span,
            ..
        } = payload
        else {
            return Ok(false);
        };
        let Some(receiver_type) = self
            .parts
            .expression_types
            .get(&UnitExpressionId::new(source, *receiver))
            .copied()
        else {
            return Ok(false);
        };
        Ok((self.container_parts(receiver_type).is_some()
            || matches!(
                self.signatures.types().get(receiver_type),
                Some(UnitTypeKind::Intrinsic {
                    constructor: IntrinsicTypeConstructor::View,
                    ..
                })
            ))
            && self
                .sources
                .slice(*name_span)
                .map_err(TypeCheckingError::from)?
                == "size")
    }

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

    #[allow(clippy::too_many_arguments)]
    fn prepare_mutable_list_method_call(
        &mut self,
        source: SourceUnitId,
        callee: ExpressionId,
        expected_name: &'static str,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<Option<PreparedMutableListCall>, CompilationUnitTypeError> {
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
        let receiver_pending =
            self.has_pending_expression_exit(source, receiver, receiver_result)?;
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
            self.check_call_arguments_without_expected(source, arguments, return_type)?;
            let err = self.error_type();
            return Ok(Some((
                receiver,
                err,
                err,
                receiver_result.falls_through,
                receiver_pending,
            )));
        }
        Ok(Some((
            receiver,
            receiver_result.ty,
            element_type,
            receiver_result.falls_through,
            receiver_pending,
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
        let Some((receiver, receiver_type, element_type, falls_through, receiver_pending)) = self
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
                self.check_call_arguments_without_expected(source, arguments, return_type)?;
                return Ok(Some(ExpressionCheck {
                    ty: self.error_type(),
                    falls_through,
                }));
            }
        }
        let element_arg = &arguments[0];
        let mut flow = CallOperandFlow::after(falls_through, receiver_pending, true);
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
            falls_through: falls_through && element_result.falls_through,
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
        let Some((receiver, receiver_type, element_type, falls_through, _)) = self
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
                self.check_call_arguments_without_expected(source, arguments, return_type)?;
                return Ok(Some(ExpressionCheck {
                    ty: self.error_type(),
                    falls_through,
                }));
            }
        }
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
        let Some((receiver, receiver_type, element_type, falls_through, receiver_pending)) = self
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
                self.check_call_arguments_without_expected(source, arguments, return_type)?;
                return Ok(Some(ExpressionCheck {
                    ty: self.error_type(),
                    falls_through,
                }));
            }
        }
        let index_arg = &arguments[0];
        let mut flow = CallOperandFlow::after(falls_through, receiver_pending, true);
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
            falls_through: falls_through && index_result.falls_through,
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
        let Some((receiver, receiver_type, element_type, falls_through, _)) = self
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
                self.check_call_arguments_without_expected(source, arguments, return_type)?;
                return Ok(Some((
                    receiver,
                    self.error_type(),
                    self.error_type(),
                    falls_through,
                )));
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
        let Some((receiver, receiver_type, element_type, falls_through, receiver_pending)) = self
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
                self.check_call_arguments_without_expected(source, arguments, return_type)?;
                return Ok(Some(ExpressionCheck {
                    ty: self.error_type(),
                    falls_through,
                }));
            }
        }
        let index_arg = &arguments[0];
        let mut flow = CallOperandFlow::after(falls_through, receiver_pending, true);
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
            falls_through: falls_through
                && index_result.falls_through
                && element_result.falls_through,
        }))
    }
}
