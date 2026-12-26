//! SPEC-0197 compilation-unit postfix、cast 与 deferred reference traversal。

use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    name_resolution::{DeclarationId, Namespace, SourceUnitId, UnitReferenceTarget},
    source::Span,
    type_checking::{
        BuiltinType, Copyability, DeferredReason, IntrinsicTypeConstructor, NominalKind,
        UnitExpressionId, UnitResultPropagationDescriptor, UnitTypeId, UnitTypeKind,
        integer::is_integer_builtin,
    },
};

use super::{
    BodyChecker, CompilationUnitTypeError, ExpressionCheck, type_graph::ConcreteTypes,
    while_flow::PendingControlSite,
};

impl BodyChecker<'_> {
    pub(super) fn check_super_member(
        &mut self,
        source: SourceUnitId,
        interface: TypeRefId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        self.resolve_static_body_type_ref(source, interface)?;
        Ok(ExpressionCheck {
            ty: if self.current_receiver.is_some_and(|ty| self.is_error(ty)) {
                self.error_type()
            } else {
                self.deferred_type(DeferredReason::MemberAccess)
            },
            falls_through: true,
        })
    }

    pub(super) fn check_non_null_assert(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        operand: ExpressionId,
        operator_span: Span,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let deferred = self.deferred_facts.len();
        let checked = self.check_expression(source, operand, None, None, return_type)?;
        let ty = match self.signatures.types().get(checked.ty) {
            Some(UnitTypeKind::Nullable(inner)) => {
                let inner = *inner;
                let expression = UnitExpressionId::new(source, expression);
                let operand_id = UnitExpressionId::new(source, operand);
                if self.storage_value_is_pending(operand_id)
                    || self.replacement_value_pending(operand_id, checked.ty, deferred)
                {
                    self.note_pending_storage_value(expression, inner);
                    return Ok(ExpressionCheck {
                        ty: inner,
                        falls_through: checked.falls_through,
                    });
                }
                let descriptor = crate::type_checking::UnitNonNullAssertionDescriptor {
                    expression,
                    operand: operand_id,
                    operator_span,
                    nullable_type: checked.ty,
                    inner_type: inner,
                    category: self.expression_category(source, operand),
                    source_category: self.non_null_assertion_source_category(source, operand)?,
                    copyability: self.copyability_of(inner),
                };
                let facts = &mut self.parts.nullable.non_null_assertions;
                facts.retain(|fact| fact.expression() != descriptor.expression());
                facts.push(descriptor);
                facts.sort_by_key(|fact| fact.expression());
                inner
            }
            Some(UnitTypeKind::Error) => self.error_type(),
            Some(UnitTypeKind::Deferred(_)) => self.deferred_type(DeferredReason::MemberAccess),
            _ => {
                self.emit(
                    codes::INVALID_OPERAND_TYPES,
                    "non-null assertion requires a nullable operand",
                    operator_span,
                )?;
                self.error_type()
            }
        };
        let non_bottom = !self.is_builtin(ty, BuiltinType::Nothing);
        let pending_exit =
            self.has_pending_expression_exit(source, operand, checked)? && non_bottom;
        self.note_pending_exit(
            PendingControlSite::Expression(UnitExpressionId::new(source, expression)),
            pending_exit,
        );
        Ok(ExpressionCheck {
            ty,
            falls_through: checked.falls_through && non_bottom,
        })
    }

    pub(super) fn check_cast(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        type_ref: TypeRefId,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let expression = self.check_expression(source, expression, None, None, return_type)?;
        self.resolve_body_type_ref(source, type_ref)?;
        Ok(ExpressionCheck {
            ty: self.deferred_type(DeferredReason::CastOrTypeTest),
            falls_through: expression.falls_through,
        })
    }

    pub(super) fn check_propagate(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        value: ExpressionId,
        question_span: Span,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let deferred = self.deferred_facts.len();
        let checked = self.check_expression(source, value, None, None, return_type)?;
        let site = UnitExpressionId::new(source, expression);
        self.parts.result_propagations.remove(&site);
        let operand = UnitExpressionId::new(source, value);
        let mut ty = self.deferred_type(DeferredReason::ErrorPropagation);
        if self.is_error(checked.ty) || self.is_error(return_type) {
            ty = self.error_type();
        } else if let Some(result_declaration) = self.names.builtin_result_declaration()
            && checked.falls_through
            && !self.storage_value_is_pending(operand)
            && !self.replacement_value_pending(operand, checked.ty, deferred)
            && !self.contains_unresolved_call_type(checked.ty)
        {
            if let Some((code, message)) =
                self.propagation_mismatch(checked.ty, return_type, result_declaration)
            {
                self.emit_maybe_label(
                    code,
                    message,
                    question_span,
                    self.current_return_span
                        .filter(|_| code == codes::TYPE_MISMATCH),
                    "enclosing callable return type",
                )?;
                ty = self.error_type();
            } else if let Some(descriptor) = self.result_propagation_descriptor(
                operand,
                checked.ty,
                return_type,
                result_declaration,
            ) {
                self.parts.result_propagations.insert(site, descriptor);
                // Err returns with the current writebacks even when Ok overwrites them later.
                if self.has_pending_expression_exit(source, value, checked)? {
                    self.record_pending_callable_return();
                }
                ty = descriptor.success_type();
            }
        }
        Ok(ExpressionCheck {
            ty,
            falls_through: checked.falls_through,
        })
    }

    fn result_propagation_descriptor(
        &self,
        operand: UnitExpressionId,
        operand_carrier: UnitTypeId,
        return_carrier: UnitTypeId,
        declaration: DeclarationId,
    ) -> Option<UnitResultPropagationDescriptor> {
        if self.contains_unresolved_call_type(return_carrier) {
            return None;
        }
        let types = self.signatures.types();
        let result_parameters = |carrier| match types.get(carrier)? {
            UnitTypeKind::Nominal {
                declaration: actual,
                arguments,
            } if *actual == declaration => {
                let [success_type, error_type] = *arguments.as_slice() else {
                    return None;
                };
                Some((success_type, error_type))
            }
            _ => None,
        };
        let (success_type, error_type) = result_parameters(operand_carrier)?;
        let (_, return_error) = result_parameters(return_carrier)?;
        if error_type != return_error {
            return None;
        }
        let builtin_scalar_payload = |ty| {
            matches!(
                types.get(ty),
                Some(UnitTypeKind::Builtin(builtin))
                    if is_integer_builtin(*builtin)
                        || matches!(
                            builtin,
                            BuiltinType::Boolean | BuiltinType::Char | BuiltinType::Float
                                | BuiltinType::Double
                        )
            )
        };
        let builtin_payload = |ty| {
            builtin_scalar_payload(ty)
                || matches!(
                    types.get(ty),
                    Some(UnitTypeKind::Builtin(
                        BuiltinType::String | BuiltinType::Unit
                    ))
                )
        };
        let nullable_scalar_or_string_success = matches!(
            types.get(success_type),
            Some(UnitTypeKind::Nullable(inner))
                if builtin_scalar_payload(*inner)
                    || types.get(*inner) == Some(&UnitTypeKind::Builtin(BuiltinType::String))
        );
        let nullable_scalar_error = matches!(
            types.get(error_type),
            Some(UnitTypeKind::Nullable(inner))
                if builtin_scalar_payload(*inner)
                    || types.get(*inner) == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        );
        let nullable_unit_success = matches!(
            types.get(success_type),
            Some(UnitTypeKind::Nullable(inner))
                if types.get(*inner) == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        );
        let nominal_error = matches!(
            types.get(error_type),
            Some(UnitTypeKind::Nominal { declaration, arguments })
                if arguments.is_empty()
                    && self.signatures.declaration(*declaration)
                        .and_then(|signature| signature.nominal())
                        .is_some_and(|nominal| match nominal.kind() {
                            NominalKind::Class => true,
                            NominalKind::ValueClass =>
                                self.copyability_of(error_type) == Copyability::Copyable,
                            NominalKind::EnumClass => matches!(
                                self.copyability_of(error_type),
                                Copyability::Copyable | Copyability::MoveOnly
                            ),
                            _ => false,
                        })
        );
        let nominal_success = matches!(
            types.get(success_type),
            Some(UnitTypeKind::Nominal { declaration, arguments })
                if arguments.is_empty()
                    && self.signatures.declaration(*declaration)
                        .and_then(|signature| signature.nominal())
                        .is_some_and(|nominal| matches!(
                            (nominal.kind(), self.copyability_of(success_type)),
                            (NominalKind::EnumClass, Copyability::Copyable | Copyability::MoveOnly)
                                | (NominalKind::ValueClass, Copyability::Copyable | Copyability::MoveOnly)
                                | (NominalKind::Class, Copyability::MoveOnly)
                        ))
        );
        let nullable_copyable_nominal_success = matches!(
            types.get(success_type),
            Some(UnitTypeKind::Nullable(inner))
                if matches!(
                    types.get(*inner),
                    Some(UnitTypeKind::Nominal { declaration, arguments })
                        if arguments.is_empty()
                            && self.copyability_of(*inner) == Copyability::Copyable
                            && self.signatures.declaration(*declaration)
                                .and_then(|signature| signature.nominal())
                                .is_some_and(|nominal| matches!(
                                    nominal.kind(),
                                    NominalKind::ValueClass | NominalKind::EnumClass
                                ))
                )
        );
        let closed_sequence_success =
            self.container_parts(success_type)
                .is_some_and(|(_, element)| {
                    matches!(
                        ConcreteTypes::default().is_concrete(types, element),
                        Ok(true)
                    )
                });
        let nested_result_success =
            result_parameters(success_type).is_some_and(|(inner_success, inner_error)| {
                builtin_payload(inner_success) && builtin_payload(inner_error)
            });
        if !(builtin_payload(success_type)
            || nullable_scalar_or_string_success
            || nullable_unit_success
            || nominal_success
            || nullable_copyable_nominal_success
            || closed_sequence_success
            || nested_result_success
            || self.closed_result_payload(success_type)
            || self.concrete_copyable_enum_success(success_type, declaration))
            || !(builtin_payload(error_type)
                || nullable_scalar_error
                || nominal_error
                || self.closed_result_payload(error_type))
        {
            return None;
        }
        let nominal = self.signatures.declaration(declaration)?.nominal()?;
        let cases = nominal.enum_cases();
        let success = cases.iter().find(|case| case.name() == "Ok")?;
        let failure = cases.iter().find(|case| case.name() == "Err")?;
        let [success_field] = success.payloads() else {
            return None;
        };
        let [error_field] = failure.payloads() else {
            return None;
        };
        if cases.len() != 2 {
            return None;
        }
        Some(UnitResultPropagationDescriptor {
            operand,
            operand_carrier,
            return_carrier,
            success_type,
            success_case: success.type_symbol(),
            success_field: success_field.symbol(),
            error_type,
            error_case: failure.type_symbol(),
            error_field: error_field.symbol(),
        })
    }

    /// 具体类型的自有载荷：范围、Map、函数值、`T?` 与闭合泛型名义类型。传播只移动整个载荷，
    /// 与其内部结构无关，`Rc` 的计数也不变。能存入 `Result` 的函数值已通过逃逸检查，不再借用
    /// 局部值；视图只能借用，不在此列。类型参数在每个实例中代入具体类型，Phase 4 再按实例核对载荷。
    fn closed_result_payload(&self, ty: UnitTypeId) -> bool {
        let types = self.signatures.types();
        if matches!(types.get(ty), Some(UnitTypeKind::TypeParameter(_))) {
            return true;
        }
        if !matches!(ConcreteTypes::default().is_concrete(types, ty), Ok(true)) {
            return false;
        }
        let storage = match types.get(ty) {
            Some(UnitTypeKind::Nullable(inner)) => *inner,
            _ => ty,
        };
        match types.get(storage) {
            Some(UnitTypeKind::Builtin(builtin)) => matches!(
                builtin,
                BuiltinType::String | BuiltinType::IntRange | BuiltinType::LongRange
            ),
            Some(UnitTypeKind::Intrinsic { constructor, .. }) => matches!(
                constructor,
                IntrinsicTypeConstructor::Array
                    | IntrinsicTypeConstructor::List
                    | IntrinsicTypeConstructor::MutableList
                    | IntrinsicTypeConstructor::Map
                    | IntrinsicTypeConstructor::MutableMap
                    | IntrinsicTypeConstructor::Box
                    | IntrinsicTypeConstructor::Rc
            ),
            Some(UnitTypeKind::Function { .. }) => storage == ty,
            Some(UnitTypeKind::Nominal { declaration, .. }) => {
                matches!(
                    self.copyability_of(storage),
                    Copyability::Copyable | Copyability::MoveOnly
                ) && self
                    .signatures
                    .declaration(*declaration)
                    .and_then(|signature| signature.nominal())
                    .is_some_and(|nominal| {
                        matches!(
                            nominal.kind(),
                            NominalKind::Class | NominalKind::ValueClass | NominalKind::EnumClass
                        )
                    })
            }
            _ => false,
        }
    }

    /// A concrete enum uses the existing layout recipe for closed or direct parameter payloads.
    fn concrete_copyable_enum_success(
        &self,
        ty: UnitTypeId,
        result_declaration: DeclarationId,
    ) -> bool {
        let types = self.signatures.types();
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = types.get(ty)
        else {
            return false;
        };
        let Some(nominal) = self
            .signatures
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
        else {
            return false;
        };
        let parameters = nominal.type_parameters();
        let mut concrete = ConcreteTypes::default();
        *declaration != result_declaration
            && !arguments.is_empty()
            && nominal.kind() == NominalKind::EnumClass
            && parameters.len() == arguments.len()
            && self.copyability_of(ty) == Copyability::Copyable
            && matches!(concrete.is_concrete(types, ty), Ok(true))
            && nominal.enum_cases().iter().all(|case| {
                case.payloads()
                    .iter()
                    .all(|payload| match types.get(payload.ty()) {
                        Some(UnitTypeKind::TypeParameter(parameter)) => {
                            parameters.contains(parameter)
                        }
                        _ => matches!(concrete.is_concrete(types, payload.ty()), Ok(true)),
                    })
            })
    }

    fn propagation_mismatch(
        &self,
        operand_type: UnitTypeId,
        return_type: UnitTypeId,
        result_declaration: DeclarationId,
    ) -> Option<(&'static str, &'static str)> {
        let Some(operand_error) = self.result_error_type(operand_type, result_declaration) else {
            return Some((
                codes::INVALID_OPERAND_TYPES,
                "error propagation requires a Result operand",
            ));
        };
        if self.contains_unresolved_call_type(return_type) {
            return None;
        }
        let Some(return_error) = self.result_error_type(return_type, result_declaration) else {
            return Some((
                codes::TYPE_MISMATCH,
                "error propagation requires a Result return type for the enclosing callable",
            ));
        };
        (operand_error != return_error
            && !self.is_error(operand_error)
            && !self.is_error(return_error))
        .then_some((
            codes::TYPE_MISMATCH,
            "error propagation requires the same Result error type as the enclosing callable",
        ))
    }

    fn result_error_type(
        &self,
        ty: UnitTypeId,
        result_declaration: DeclarationId,
    ) -> Option<UnitTypeId> {
        let types = self.signatures.types();
        let root = match types.get(ty)? {
            UnitTypeKind::EnumCase { root, .. } => types.get(*root)?,
            kind => kind,
        };
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = root
        else {
            return None;
        };
        let [_, error] = arguments.as_slice() else {
            return None;
        };
        (*declaration == result_declaration).then_some(*error)
    }

    pub(super) fn check_callable_reference(
        &mut self,
        source: SourceUnitId,
        receiver: Option<ExpressionId>,
        name_span: Span,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        if receiver.is_none()
            && let Some(UnitReferenceTarget::Declaration(declaration)) =
                self.reference(source, name_span, Namespace::Value)
            && let Some(ty) = self
                .signatures
                .declaration(*declaration)
                .and_then(|signature| signature.callable())
                .and_then(|callable| callable.unbound_reference_type())
        {
            return Ok(ExpressionCheck {
                ty,
                falls_through: true,
            });
        }
        let falls_through = match receiver {
            Some(receiver) => {
                self.check_expression(source, receiver, None, None, return_type)?
                    .falls_through
            }
            None => true,
        };
        Ok(ExpressionCheck {
            ty: self.deferred_type(DeferredReason::OverloadSelection),
            falls_through,
        })
    }
}
