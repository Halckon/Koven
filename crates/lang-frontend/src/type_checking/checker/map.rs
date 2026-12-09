#[path = "map_consume.rs"]
mod map_consume;
#[path = "map_require.rs"]
mod map_require;
#[path = "map_with.rs"]
mod map_with;
use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    parser::{AssignmentOperator, CallArgument, Expression},
    source::Span,
    type_checking::{
        BuiltinType, Capability, Copyability, IntrinsicCallable, IntrinsicTypeConstructor,
        TypeCheckingError, TypeId, TypeKind, TypeParameterBound,
    },
};

use super::{CallRecovery, Checker, ExprCheck, container::ContainerCall};

impl Checker<'_> {
    /// SPEC-0896：判定给定类型是否满足 `Equatable` 能力约束（与 compilation-unit 同一保守子集）。
    pub(in crate::type_checking) fn is_equatable_type(&self, ty: TypeId) -> bool {
        match self.kind(ty) {
            TypeKind::Builtin(builtin) => builtin.has_equatable_implementation(),
            TypeKind::TypeParameter(symbol) => self
                .type_parameters
                .iter()
                .find(|descriptor| descriptor.symbol() == *symbol)
                .is_some_and(|descriptor| {
                    matches!(
                        descriptor.bound(),
                        TypeParameterBound::Capability(
                            Capability::Equatable | Capability::Hashable | Capability::Comparable
                        )
                    )
                }),
            _ => self.is_hashable_type(ty),
        }
    }

    /// SPEC-0900：单文件旧检查器的 Comparable 判定，与 compilation-unit 子集一致。
    pub(in crate::type_checking) fn is_comparable_type(&self, ty: TypeId) -> bool {
        match self.kind(ty) {
            TypeKind::Builtin(builtin) => builtin.has_comparable_implementation(),
            TypeKind::TypeParameter(symbol) => self
                .type_parameters
                .iter()
                .find(|descriptor| descriptor.symbol() == *symbol)
                .is_some_and(|descriptor| {
                    descriptor.bound() == TypeParameterBound::Capability(Capability::Comparable)
                }),
            _ => false,
        }
    }

    /// 判定给定类型是否满足 `Hashable` 能力约束。
    pub(in crate::type_checking) fn is_hashable_type(&self, ty: TypeId) -> bool {
        match self.kind(ty) {
            TypeKind::Builtin(builtin) => builtin.has_hashable_implementation(),
            TypeKind::TypeParameter(symbol) => self
                .type_parameters
                .iter()
                .find(|descriptor| descriptor.symbol() == *symbol)
                .is_some_and(|descriptor| {
                    descriptor.bound() == TypeParameterBound::Capability(Capability::Hashable)
                }),
            _ => false,
        }
    }

    /// 若类型是 `Map<K, V>` 或 `MutableMap<K, V>`，返回 `(constructor, key_type, value_type)`。
    pub(super) fn map_parts(
        &self,
        ty: TypeId,
    ) -> Option<(IntrinsicTypeConstructor, TypeId, TypeId)> {
        let TypeKind::Intrinsic {
            constructor,
            arguments,
        } = self.kind(ty)
        else {
            return None;
        };
        if matches!(
            *constructor,
            IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap
        ) && arguments.len() == 2
        {
            Some((*constructor, arguments[0], arguments[1]))
        } else {
            None
        }
    }

    /// 检查 `mapOf()` 与 `mutableMapOf()` 构造调用。
    pub(super) fn check_map_construction_call(
        &mut self,
        call: ContainerCall<'_>,
        callable: IntrinsicCallable,
        expected: Option<TypeId>,
    ) -> Result<ExprCheck, TypeCheckingError> {
        let target_constructor = match callable {
            IntrinsicCallable::MapOf => IntrinsicTypeConstructor::Map,
            IntrinsicCallable::MutableMapOf => IntrinsicTypeConstructor::MutableMap,
            _ => unreachable!(),
        };

        let (key_type, value_type) = if call.type_arguments.len() == 2 {
            let key = self.resolve_type_ref(call.type_arguments[0])?;
            let val = self.resolve_type_ref(call.type_arguments[1])?;
            (key, val)
        } else if call.type_arguments.is_empty() {
            if let Some(expected_ty) = expected.map(|ty| match self.kind(ty) {
                TypeKind::Nullable(inner) => *inner,
                _ => ty,
            }) && let Some((expected_ctor, k, v)) = self.map_parts(expected_ty)
                && expected_ctor == target_constructor
            {
                (k, v)
            } else {
                self.emit(
                    self.cannot_infer_container_element_code,
                    "cannot infer Map key and value types without type arguments or contextual type",
                    call.span,
                )?;
                return self.failed_map_construction(call.expression, call.arguments);
            }
        } else {
            self.emit(
                self.type_argument_arity_code,
                "map construction accepts exactly two type arguments",
                call.span,
            )?;
            return self.failed_map_construction(call.expression, call.arguments);
        };

        if self.is_error(key_type) || self.is_error(value_type) {
            return self.failed_map_construction(call.expression, call.arguments);
        }

        if !self.is_hashable_type(key_type) {
            let key_span = if !call.type_arguments.is_empty() {
                self.ast().type_refs().get(call.type_arguments[0])?.span()
            } else {
                call.span
            };
            self.emit(
                self.hashable_type_argument_bound_code,
                "Map key type must be Hashable",
                key_span,
            )?;
            return self.failed_map_construction(call.expression, call.arguments);
        }

        if !self.is_structurally_storable_type(value_type) {
            let val_span = if !call.type_arguments.is_empty() {
                self.ast().type_refs().get(call.type_arguments[1])?.span()
            } else {
                call.span
            };
            self.emit(
                self.invalid_container_element_code,
                "container value type is not structurally storable",
                val_span,
            )?;
            return self.failed_map_construction(call.expression, call.arguments);
        }

        if !call.arguments.is_empty() {
            self.emit(
                self.call_argument_arity_code,
                "mapOf and mutableMapOf do not accept arguments in v1",
                call.span,
            )?;
            return self.failed_map_construction(call.expression, call.arguments);
        }

        let map_ty = self.types.intern(TypeKind::Intrinsic {
            constructor: target_constructor,
            arguments: vec![key_type, value_type],
        });

        self.map_descriptors.constructions.push(
            crate::type_checking::MapConstructionDescriptor::new(
                call.expression,
                callable,
                map_ty,
                key_type,
                value_type,
            ),
        );

        Ok(ExprCheck {
            ty: map_ty,
            falls_through: true,
        })
    }

    fn failed_map_construction(
        &mut self,
        expression: ExpressionId,
        arguments: &[CallArgument],
    ) -> Result<ExprCheck, TypeCheckingError> {
        let mut ordinary = true;
        let mut reachable = true;
        for argument in arguments {
            self.check_operand_flow(argument.value, None, None, &mut ordinary, &mut reachable)?;
        }
        self.note_pending_exit(expression, reachable);
        Ok(ExprCheck {
            ty: self.error_type(),
            falls_through: ordinary,
        })
    }

    pub(super) fn check_rejected_map_method_operands(
        &mut self,
        expression: ExpressionId,
        receiver: ExpressionId,
        receiver_falls_through: bool,
        arguments: &[CallArgument],
    ) -> Result<ExprCheck, TypeCheckingError> {
        let mut ordinary = receiver_falls_through;
        let mut reachable = self.pending_expression_exit(receiver, receiver_falls_through);
        for argument in arguments {
            self.check_operand_flow(argument.value, None, None, &mut ordinary, &mut reachable)?;
        }
        self.note_pending_exit(expression, reachable);
        Ok(ExprCheck {
            ty: self.error_type(),
            falls_through: ordinary,
        })
    }

    /// 检查 Map 相关的成员属性访问（如 `map.size`）。
    pub(super) fn check_map_member_type(
        &mut self,
        expression: ExpressionId,
        receiver_expression: ExpressionId,
        receiver: TypeId,
        name: &str,
        name_span: Span,
    ) -> Result<Option<TypeId>, TypeCheckingError> {
        let Some((_constructor, _key_type, _value_type)) = self.map_parts(receiver) else {
            return Ok(None);
        };

        if name == "size" {
            self.map_descriptors
                .sizes
                .push(crate::type_checking::MapSizeDescriptor::new(
                    expression,
                    receiver_expression,
                    receiver,
                ));
            return Ok(Some(self.builtin(BuiltinType::Int)));
        }

        if matches!(
            name,
            "get" | "put" | "remove" | "contains" | "requireValue" | "withValue" | "consume"
        ) {
            self.emit(
                self.invalid_container_member_code,
                &format!("Map.{name} must be called as a method"),
                name_span,
            )?;
            return Ok(Some(self.error_type()));
        }

        Ok(None)
    }

    /// 检查 Map 相关的成员方法调用（`get`, `put`, `remove`, `contains`）。
    pub(super) fn check_map_method_call(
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

        let name = self.sources.slice(name_span)?;
        if !matches!(
            name,
            "get" | "put" | "remove" | "contains" | "requireValue" | "withValue" | "consume"
        ) {
            return Ok(None);
        }

        let receiver_result = self.check_expression(receiver, None, None)?;
        let Some((constructor, key_type, value_type)) = self.map_parts(receiver_result.ty) else {
            return Ok(None);
        };

        if !type_arguments.is_empty() {
            self.emit(
                self.type_argument_arity_code,
                "Map methods do not accept type arguments",
                call_span,
            )?;
            return self
                .check_rejected_map_method_operands(
                    expression,
                    receiver,
                    receiver_result.falls_through,
                    arguments,
                )
                .map(Some);
        }

        match name {
            "consume" => Ok(Some(self.check_map_consume_call(
                expression,
                receiver,
                receiver_result,
                constructor,
                key_type,
                value_type,
                arguments,
                call_span,
                name_span,
            )?)),
            "withValue" => Ok(Some(self.check_map_with_call(
                expression,
                receiver,
                receiver_result.falls_through,
                key_type,
                value_type,
                arguments,
                call_span,
            )?)),
            "requireValue" => Ok(Some(self.check_map_require_call(
                expression,
                receiver,
                receiver_result.falls_through,
                key_type,
                value_type,
                arguments,
                call_span,
                name_span,
                self.ast().expressions().get(receiver)?.span(),
            )?)),

            "get" => {
                let check = self.check_map_get_call(
                    expression,
                    receiver,
                    receiver_result.falls_through,
                    key_type,
                    value_type,
                    arguments,
                    call_span,
                )?;
                Ok(Some(check))
            }
            "contains" => {
                let check = self.check_map_contains_call(
                    expression,
                    receiver,
                    receiver_result.falls_through,
                    key_type,
                    arguments,
                    call_span,
                )?;
                Ok(Some(check))
            }
            "put" => {
                if constructor != IntrinsicTypeConstructor::MutableMap {
                    self.emit(
                        self.invalid_container_member_code,
                        "read-only Map does not support 'put'; use MutableMap",
                        name_span,
                    )?;
                    return self
                        .check_rejected_map_method_operands(
                            expression,
                            receiver,
                            receiver_result.falls_through,
                            arguments,
                        )
                        .map(Some);
                }
                let check = self.check_map_put_call(
                    expression,
                    receiver,
                    receiver_result.falls_through,
                    key_type,
                    value_type,
                    arguments,
                    call_span,
                )?;
                Ok(Some(check))
            }
            "remove" => {
                if constructor != IntrinsicTypeConstructor::MutableMap {
                    self.emit(
                        self.invalid_container_member_code,
                        "read-only Map does not support 'remove'; use MutableMap",
                        name_span,
                    )?;
                    return self
                        .check_rejected_map_method_operands(
                            expression,
                            receiver,
                            receiver_result.falls_through,
                            arguments,
                        )
                        .map(Some);
                }
                let check = self.check_map_remove_call(
                    expression,
                    receiver,
                    receiver_result.falls_through,
                    key_type,
                    value_type,
                    arguments,
                    call_span,
                )?;
                Ok(Some(check))
            }
            _ => Ok(None),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn check_map_get_call(
        &mut self,
        call_expression: ExpressionId,
        receiver: ExpressionId,
        receiver_falls_through: bool,
        key_type: TypeId,
        value_type: TypeId,
        arguments: &[CallArgument],
        call_span: Span,
    ) -> Result<ExprCheck, TypeCheckingError> {
        if arguments.len() != 1 {
            self.emit(
                self.call_argument_arity_code,
                "Map.get expects exactly 1 argument",
                call_span,
            )?;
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
        let key_mismatch = !self.is_error(arg_result.ty)
            && !self.is_deferred(arg_result.ty)
            && !self.assignable(arg_result.ty, key_type);
        if key_mismatch {
            self.mismatch(
                self.ast().expressions().get(arg.value)?.span(),
                None,
                arg_result.ty,
                key_type,
            )?;
        }

        if self.copyability_of(value_type) == Copyability::MoveOnly {
            let code = codes::catalog()?
                .resolve(codes::MOVE_FROM_CONTAINER_ELEMENT)
                .expect("MOVE_FROM_CONTAINER_ELEMENT catalog resolve");
            self.emit(
                code,
                "cannot move MoveOnly map value by get; use requireValue or withValue",
                call_span,
            )?;
            return Ok(ExprCheck {
                ty: self.error_type(),
                falls_through: receiver_falls_through && arg_result.falls_through,
            });
        }

        if matches!(self.kind(value_type), TypeKind::Nullable(_)) {
            self.emit(
                codes::catalog()?.resolve(codes::INVALID_CONTAINER_MEMBER)?,
                "nullable map values require withValue to distinguish Missing from Found(null)",
                call_span,
            )?;
            return Ok(ExprCheck {
                ty: self.error_type(),
                falls_through: receiver_falls_through && arg_result.falls_through,
            });
        }
        if key_mismatch {
            return Ok(ExprCheck {
                ty: self.error_type(),
                falls_through: receiver_falls_through && arg_result.falls_through,
            });
        }
        Ok(self.finish_map_get(
            call_expression,
            receiver,
            (arg.value, arg_result),
            (key_type, value_type),
            receiver_falls_through,
        ))
    }

    fn finish_map_get(
        &mut self,
        expression: ExpressionId,
        receiver: ExpressionId,
        (key, checked_key): (ExpressionId, ExprCheck),
        (key_type, value_type): (TypeId, TypeId),
        receiver_falls_through: bool,
    ) -> ExprCheck {
        let falls_through = receiver_falls_through && checked_key.falls_through;
        let recovery = self.call_operand_recovery(key, checked_key.ty);
        if recovery == Some(CallRecovery::Rejected) {
            return ExprCheck {
                ty: self.error_type(),
                falls_through,
            };
        }
        let ty = self.types.intern(TypeKind::Nullable(value_type));
        if let Some(recovery) = recovery {
            self.call_recoveries.insert(expression.index(), recovery);
        } else {
            self.map_descriptors
                .gets
                .push(crate::type_checking::MapGetDescriptor::new(
                    expression, receiver, key, key_type, value_type, ty,
                ));
        }
        ExprCheck { ty, falls_through }
    }

    fn check_map_contains_call(
        &mut self,
        call_expression: ExpressionId,
        receiver: ExpressionId,
        receiver_falls_through: bool,
        key_type: TypeId,
        arguments: &[CallArgument],
        call_span: Span,
    ) -> Result<ExprCheck, TypeCheckingError> {
        if arguments.len() != 1 {
            self.emit(
                self.call_argument_arity_code,
                "Map.contains expects exactly 1 argument",
                call_span,
            )?;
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
            .contains_calls
            .push(crate::type_checking::MapContainsDescriptor::new(
                call_expression,
                receiver,
                arg.value,
                key_type,
            ));
        Ok(ExprCheck {
            ty: self.builtin(BuiltinType::Boolean),
            falls_through: receiver_falls_through && arg_result.falls_through,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn check_map_put_call(
        &mut self,
        call_expression: ExpressionId,
        receiver: ExpressionId,
        receiver_falls_through: bool,
        key_type: TypeId,
        value_type: TypeId,
        arguments: &[CallArgument],
        call_span: Span,
    ) -> Result<ExprCheck, TypeCheckingError> {
        if arguments.len() != 2 {
            self.emit(
                self.call_argument_arity_code,
                "MutableMap.put expects exactly 2 arguments (key, value)",
                call_span,
            )?;
            return self.check_rejected_map_method_operands(
                call_expression,
                receiver,
                receiver_falls_through,
                arguments,
            );
        }

        let key_arg = &arguments[0];
        let val_arg = &arguments[1];
        let mut ordinary = receiver_falls_through;
        let mut reachable = self.pending_expression_exit(receiver, receiver_falls_through);
        let key_result = self.check_operand_flow(
            key_arg.value,
            Some(key_type),
            None,
            &mut ordinary,
            &mut reachable,
        )?;
        let val_result = self.check_operand_flow(
            val_arg.value,
            Some(value_type),
            None,
            &mut ordinary,
            &mut reachable,
        )?;
        self.note_pending_exit(call_expression, reachable);

        if !self.is_error(key_result.ty)
            && !self.is_deferred(key_result.ty)
            && !self.assignable(key_result.ty, key_type)
        {
            self.mismatch(
                self.ast().expressions().get(key_arg.value)?.span(),
                None,
                key_result.ty,
                key_type,
            )?;
        }

        if !self.is_error(val_result.ty)
            && !self.is_deferred(val_result.ty)
            && !self.assignable(val_result.ty, value_type)
        {
            self.mismatch(
                self.ast().expressions().get(val_arg.value)?.span(),
                None,
                val_result.ty,
                value_type,
            )?;
        }

        self.map_descriptors
            .puts
            .push(crate::type_checking::MapPutDescriptor::new(
                call_expression,
                receiver,
                key_arg.value,
                val_arg.value,
                key_type,
                value_type,
            ));
        Ok(ExprCheck {
            ty: self.builtin(BuiltinType::Unit),
            falls_through: receiver_falls_through
                && key_result.falls_through
                && val_result.falls_through,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn check_map_remove_call(
        &mut self,
        call_expression: ExpressionId,
        receiver: ExpressionId,
        receiver_falls_through: bool,
        key_type: TypeId,
        value_type: TypeId,
        arguments: &[CallArgument],
        call_span: Span,
    ) -> Result<ExprCheck, TypeCheckingError> {
        if arguments.len() != 1 {
            self.emit(
                self.call_argument_arity_code,
                "MutableMap.remove expects exactly 1 argument",
                call_span,
            )?;
            return self.check_rejected_map_method_operands(
                call_expression,
                receiver,
                receiver_falls_through,
                arguments,
            );
        }

        let key_arg = &arguments[0];
        let mut ordinary = receiver_falls_through;
        let mut reachable = self.pending_expression_exit(receiver, receiver_falls_through);
        let key_result = self.check_operand_flow(
            key_arg.value,
            Some(key_type),
            None,
            &mut ordinary,
            &mut reachable,
        )?;
        self.note_pending_exit(call_expression, reachable);
        if !self.is_error(key_result.ty)
            && !self.is_deferred(key_result.ty)
            && !self.assignable(key_result.ty, key_type)
        {
            self.mismatch(
                self.ast().expressions().get(key_arg.value)?.span(),
                None,
                key_result.ty,
                key_type,
            )?;
        }

        let nullable_val = if matches!(self.kind(value_type), TypeKind::Nullable(_)) {
            value_type
        } else {
            self.types.intern(TypeKind::Nullable(value_type))
        };
        self.map_descriptors
            .removes
            .push(crate::type_checking::MapRemoveDescriptor::new(
                call_expression,
                receiver,
                key_arg.value,
                key_type,
                value_type,
                nullable_val,
            ));
        Ok(ExprCheck {
            ty: nullable_val,
            falls_through: receiver_falls_through && key_result.falls_through,
        })
    }

    /// 检查 Map 下标查询 `map[key]`。
    pub(super) fn check_map_index(
        &mut self,
        expression: ExpressionId,
        receiver: ExpressionId,
        receiver_result: ExprCheck,
        index: ExpressionId,
    ) -> Result<Option<ExprCheck>, TypeCheckingError> {
        self.call_recoveries.remove(&expression.index());
        let Some((_constructor, key_type, value_type)) = self.map_parts(receiver_result.ty) else {
            return Ok(None);
        };

        let mut ordinary = receiver_result.falls_through;
        let mut reachable = self.pending_expression_exit(receiver, receiver_result.falls_through);
        let index_result =
            self.check_operand_flow(index, Some(key_type), None, &mut ordinary, &mut reachable)?;
        self.note_pending_exit(expression, reachable);
        if !self.assignable(index_result.ty, key_type)
            && !self.is_error(index_result.ty)
            && !self.is_deferred(index_result.ty)
        {
            self.emit(
                self.invalid_container_index_code,
                "map index key type does not match map key type",
                self.ast().expressions().get(index)?.span(),
            )?;
            self.call_recoveries
                .insert(expression.index(), CallRecovery::Rejected);
            return Ok(Some(ExprCheck {
                ty: self.error_type(),
                falls_through: receiver_result.falls_through && index_result.falls_through,
            }));
        }

        if self.is_error(index_result.ty)
            && self.call_operand_recovery(index, index_result.ty) == Some(CallRecovery::Rejected)
        {
            return Ok(Some(ExprCheck {
                ty: self.error_type(),
                falls_through: receiver_result.falls_through && index_result.falls_through,
            }));
        }

        if self.copyability_of(value_type) == Copyability::MoveOnly {
            let code = codes::catalog()?
                .resolve(codes::MOVE_FROM_CONTAINER_ELEMENT)
                .expect("MOVE_FROM_CONTAINER_ELEMENT catalog resolve");
            self.emit(
                code,
                "cannot move MoveOnly map value by index; use requireValue or withValue",
                self.ast().expressions().get(expression)?.span(),
            )?;
            self.call_recoveries
                .insert(expression.index(), CallRecovery::Rejected);
            return Ok(Some(ExprCheck {
                ty: self.error_type(),
                falls_through: receiver_result.falls_through && index_result.falls_through,
            }));
        }

        if matches!(self.kind(value_type), TypeKind::Nullable(_)) {
            self.emit(
                codes::catalog()?.resolve(codes::INVALID_CONTAINER_MEMBER)?,
                "nullable map values require withValue to distinguish Missing from Found(null)",
                self.ast().expressions().get(expression)?.span(),
            )?;
            self.call_recoveries
                .insert(expression.index(), CallRecovery::Rejected);
            return Ok(Some(ExprCheck {
                ty: self.error_type(),
                falls_through: receiver_result.falls_through && index_result.falls_through,
            }));
        }
        Ok(Some(self.finish_map_get(
            expression,
            receiver,
            (index, index_result),
            (key_type, value_type),
            receiver_result.falls_through,
        )))
    }

    /// 检查 Map 下标赋值 `mutableMap[key] = value`。
    pub(super) fn check_map_assignment(
        &mut self,
        target: ExpressionId,
        operator: AssignmentOperator,
        operator_span: Span,
        value: ExpressionId,
    ) -> Result<Option<ExprCheck>, TypeCheckingError> {
        let Expression::Index { receiver, index } =
            self.ast().expressions().get(target)?.payload().clone()
        else {
            return Ok(None);
        };

        let receiver_result = self.check_expression(receiver, None, None)?;
        let Some((constructor, key_type, value_type)) = self.map_parts(receiver_result.ty) else {
            return Ok(None);
        };

        let mut ordinary = receiver_result.falls_through;
        let mut reachable = self.pending_expression_exit(receiver, receiver_result.falls_through);
        if constructor != IntrinsicTypeConstructor::MutableMap {
            self.emit(
                self.immutable_container_place_code,
                "cannot mutate read-only Map; use MutableMap",
                operator_span,
            )?;
            self.check_operand_flow(index, Some(key_type), None, &mut ordinary, &mut reachable)?;
            self.note_pending_exit(target, reachable);
            self.check_operand_flow(value, Some(value_type), None, &mut ordinary, &mut reachable)?;
            return Ok(Some(ExprCheck {
                ty: self.error_type(),
                falls_through: ordinary,
            }));
        }

        if operator != AssignmentOperator::Assign {
            self.emit(
                self.invalid_container_member_code,
                "Map subscript assignment supports only '=' operator",
                operator_span,
            )?;
        }

        let index_result =
            self.check_operand_flow(index, Some(key_type), None, &mut ordinary, &mut reachable)?;
        self.note_pending_exit(target, reachable);
        if !self.assignable(index_result.ty, key_type)
            && !self.is_error(index_result.ty)
            && !self.is_deferred(index_result.ty)
        {
            self.emit(
                self.invalid_container_index_code,
                "map index key type does not match map key type",
                self.ast().expressions().get(index)?.span(),
            )?;
        }

        let val_result =
            self.check_operand_flow(value, Some(value_type), None, &mut ordinary, &mut reachable)?;
        if !self.assignable(val_result.ty, value_type)
            && !self.is_error(val_result.ty)
            && !self.is_deferred(val_result.ty)
        {
            self.mismatch(
                self.ast().expressions().get(value)?.span(),
                None,
                val_result.ty,
                value_type,
            )?;
        }

        self.map_descriptors
            .puts
            .push(crate::type_checking::MapPutDescriptor::new(
                target, receiver, index, value, key_type, value_type,
            ));

        Ok(Some(ExprCheck {
            ty: self.builtin(BuiltinType::Unit),
            falls_through: receiver_result.falls_through
                && index_result.falls_through
                && val_result.falls_through,
        }))
    }
}
