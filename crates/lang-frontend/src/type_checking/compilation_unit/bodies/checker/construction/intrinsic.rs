//! compilation-unit compiler-bound `Box` / `Rc` construction，以及受信 text 源 `StringBuilder` 的构造闸门。

use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    name_resolution::{DeclarationId, SourceUnitId},
    parser::CallArgument,
    source::Span,
    type_checking::{
        CompilationUnitTypeError, IntrinsicTypeConstructor, NominalKind, ParameterMode,
        TypeCheckingError, UnitConstructionArgumentDescriptor, UnitConstructionDescriptor,
        UnitConstructionInstanceKey, UnitConstructionTarget, UnitExpressionId, UnitTypeId,
        UnitTypeKind,
        argument_mapping::{MappedParameter, map_arguments},
    },
};

use super::super::{call_operand_flow::CallOperandFlow, while_flow::PendingControlSite};
use super::{BodyChecker, ExpressionCheck, Target};

impl BodyChecker<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_intrinsic_construction(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        call_span: Span,
        callee_span: Span,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        target: Target,
        expected: Option<UnitTypeId>,
        expected_span: Option<Span>,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let (parameter_name, construction_target, constructor) = match target {
            Target::Box => (
                "element",
                UnitConstructionTarget::IntrinsicBox,
                IntrinsicTypeConstructor::Box,
            ),
            Target::Rc => (
                "value",
                UnitConstructionTarget::IntrinsicRc,
                IntrinsicTypeConstructor::Rc,
            ),
            Target::Nominal(_) | Target::EnumCase(_) | Target::Invalid => {
                unreachable!("source or invalid target passed as intrinsic construction")
            }
        };
        let parameters = [MappedParameter {
            name: Some(parameter_name.to_owned()),
            mode: ParameterMode::Value,
            ty: self.error_type(),
            span: None,
        }];
        let mapping = match map_arguments(
            self.sources,
            &parameters,
            arguments,
            call_span,
            |argument| Ok(self.is_syntactic_place(source, argument)),
        )? {
            Ok(mapping) => mapping,
            Err(error) => {
                self.emit_mapping_error(error)?;
                return self.failed_intrinsic_construction(
                    source,
                    expression,
                    type_arguments,
                    arguments,
                    return_type,
                );
            }
        };
        let operand = arguments[0].value;
        let diagnostics = self.diagnostics.len();
        let deferred = self.deferred_facts.len();
        let payload = match type_arguments {
            [] => {
                if let Some(expected_payload) =
                    self.expected_intrinsic_payload(expected, constructor)
                {
                    expected_payload
                } else {
                    let inferred = self
                        .check_expression(source, operand, None, None, return_type)?
                        .ty;
                    self.widen_inferred_storage_type(inferred)
                }
            }
            [type_ref] => self.resolve_body_type_ref(source, *type_ref)?,
            _ => {
                let message = if matches!(target, Target::Box) {
                    "Box constructor accepts exactly one type argument"
                } else {
                    "Rc constructor accepts at most one type argument"
                };
                self.emit(codes::TYPE_ARGUMENT_ARITY, message, callee_span)?;
                return self.failed_intrinsic_construction(
                    source,
                    expression,
                    type_arguments,
                    arguments,
                    return_type,
                );
            }
        };
        let expression_id = UnitExpressionId::new(source, expression);
        if self.construction_type_contains_poison(payload) {
            let checked = self.check_expression(source, operand, None, None, return_type)?;
            let exits = self.has_pending_expression_exit(source, operand, checked)?;
            self.note_pending_exit(PendingControlSite::Expression(expression_id), exits);
            return Ok(ExpressionCheck {
                ty: self.error_type(),
                falls_through: checked.falls_through,
            });
        }
        let operand_span = self
            .file(source)
            .ast()
            .expressions()
            .get(operand)
            .map_err(TypeCheckingError::from)?
            .span();
        if matches!(target, Target::Box) && !self.is_concrete_boxable(payload) {
            self.emit(
                codes::INVALID_BOX_ARGUMENT,
                "Box type argument must be a concrete value class or enum class instance",
                operand_span,
            )?;
            let checked = self.check_expression(source, operand, None, None, return_type)?;
            let exits = self.has_pending_expression_exit(source, operand, checked)?;
            self.note_pending_exit(PendingControlSite::Expression(expression_id), exits);
            return Ok(ExpressionCheck {
                ty: self.error_type(),
                falls_through: checked.falls_through,
            });
        }
        if matches!(target, Target::Rc) && !self.is_structurally_storable_type(payload) {
            self.emit(
                codes::INVALID_CONTAINER_ELEMENT,
                "Rc payload type is not structurally storable",
                operand_span,
            )?;
            let checked = self.check_expression(source, operand, None, None, return_type)?;
            let exits = self.has_pending_expression_exit(source, operand, checked)?;
            self.note_pending_exit(PendingControlSite::Expression(expression_id), exits);
            return Ok(ExpressionCheck {
                ty: self.error_type(),
                falls_through: checked.falls_through,
            });
        }
        let result_type = self.signatures.types_mut().intern(UnitTypeKind::Intrinsic {
            constructor,
            arguments: vec![payload],
        });
        self.finish_intrinsic_construction(
            source,
            expression,
            construction_target,
            parameter_name,
            payload,
            result_type,
            arguments,
            &mapping,
            expected,
            expected_span,
            return_type,
            diagnostics,
            deferred,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_intrinsic_construction(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        target: UnitConstructionTarget,
        parameter_name: &str,
        parameter_type: UnitTypeId,
        result_type: UnitTypeId,
        arguments: &[CallArgument],
        mapping: &[usize],
        expected: Option<UnitTypeId>,
        expected_span: Option<Span>,
        return_type: UnitTypeId,
        diagnostics: usize,
        deferred: usize,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let argument = &arguments[0];
        let argument_key = UnitExpressionId::new(source, argument.value);
        let already_checked = self.parts.expression_types.contains_key(&argument_key);
        let checked = self.check_expression(
            source,
            argument.value,
            Some(parameter_type),
            None,
            return_type,
        )?;
        let operand_exits = self.has_pending_expression_exit(source, argument.value, checked)?;
        self.note_pending_exit(
            PendingControlSite::Expression(UnitExpressionId::new(source, expression)),
            operand_exits,
        );
        if already_checked
            && !self.is_error(checked.ty)
            && !self.is_deferred(checked.ty)
            && !self.assignable(checked.ty, parameter_type)
        {
            let primary = self
                .file(source)
                .ast()
                .expressions()
                .get(argument.value)
                .map_err(TypeCheckingError::from)?
                .span();
            self.emit(
                codes::TYPE_MISMATCH,
                "expression type does not match the expected type",
                primary,
            )?;
            return Ok(ExpressionCheck {
                ty: self.error_type(),
                falls_through: checked.falls_through,
            });
        }
        if self.construction_type_contains_poison(checked.ty)
            || self.diagnostics.len() != diagnostics
        {
            return Ok(ExpressionCheck {
                ty: self.error_type(),
                falls_through: checked.falls_through,
            });
        }
        let expression_span = self
            .file(source)
            .ast()
            .expressions()
            .get(expression)
            .map_err(TypeCheckingError::from)?
            .span();
        if checked.falls_through
            && !self.validate_construction_result(
                result_type,
                expected,
                expression_span,
                expected_span,
            )?
        {
            return Ok(self.failed_construction());
        }
        if self.has_pending_storage_value_since(deferred) {
            self.note_pending_storage_value(UnitExpressionId::new(source, expression), result_type);
            return Ok(ExpressionCheck {
                ty: result_type,
                falls_through: checked.falls_through,
            });
        }
        let parameter_index = mapping[0];
        self.parts.constructions.push(UnitConstructionDescriptor {
            expression: UnitExpressionId::new(source, expression),
            instance: UnitConstructionInstanceKey {
                target,
                type_arguments: vec![parameter_type],
            },
            result_type,
            arguments: vec![UnitConstructionArgumentDescriptor {
                parameter_index,
                parameter_symbol: None,
                parameter_name: parameter_name.to_owned(),
                parameter_type,
                argument: argument_key,
                evaluation_index: 0,
                category: self.expression_category(source, argument.value),
            }],
        });
        Ok(ExpressionCheck {
            ty: result_type,
            falls_through: checked.falls_through,
        })
    }

    fn failed_intrinsic_construction(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        type_arguments: &[TypeRefId],
        arguments: &[CallArgument],
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        for &type_ref in type_arguments {
            self.resolve_body_type_ref(source, type_ref)?;
        }
        let mut flow = CallOperandFlow::new(self.tracks_pending_call_flow());
        for argument in arguments {
            flow.check(self, source, argument.value, None, None, return_type)?;
        }
        flow.record_completion(self, UnitExpressionId::new(source, expression));
        Ok(ExpressionCheck {
            ty: self.error_type(),
            falls_through: flow.falls_through(),
        })
    }

    pub(in super::super) fn widen_inferred_storage_type(&mut self, ty: UnitTypeId) -> UnitTypeId {
        match self.signatures.types().get(ty) {
            Some(UnitTypeKind::EnumCase { root, .. }) => *root,
            Some(UnitTypeKind::Nullable(inner)) => match self.signatures.types().get(*inner) {
                Some(UnitTypeKind::EnumCase { root, .. }) => {
                    let root = *root;
                    self.signatures
                        .types_mut()
                        .intern(UnitTypeKind::Nullable(root))
                }
                _ => ty,
            },
            _ => ty,
        }
    }

    fn expected_intrinsic_payload(
        &self,
        expected: Option<UnitTypeId>,
        constructor: IntrinsicTypeConstructor,
    ) -> Option<UnitTypeId> {
        if self.candidate_local_expected {
            return None;
        }
        let expected = expected.map(|ty| match self.signatures.types().get(ty) {
            Some(UnitTypeKind::Nullable(inner)) => *inner,
            _ => ty,
        })?;
        let Some(UnitTypeKind::Intrinsic {
            constructor: expected_constructor,
            arguments,
        }) = self.signatures.types().get(expected)
        else {
            return None;
        };
        if *expected_constructor != constructor || arguments.len() != 1 {
            return None;
        }
        let payload = arguments[0];
        self.complete_construction_expected(payload)
            .then_some(payload)
    }

    fn is_concrete_boxable(&self, ty: UnitTypeId) -> bool {
        let Some(UnitTypeKind::Nominal { declaration, .. }) = self.signatures.types().get(ty)
        else {
            return false;
        };
        self.signatures
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
            .is_some_and(|nominal| {
                matches!(
                    nominal.kind(),
                    NominalKind::ValueClass | NominalKind::EnumClass
                )
            })
    }

    /// class / value class 可构造；SPEC-1590：受信 big 源的 `BigInt`、`BigDecimal` 同样只在该源内构造。
    /// SPEC-0913：受信 text 标准源声明的 `StringBuilder`
    /// 只允许在受信 text 源内构造。其存储为原始 UTF-8 字节，用户若可直接构造就能放入
    /// 非法字节并经 `toString` 交付非法 String；用户只能经 `buildString` 取得 inout 视图。
    pub(super) fn is_constructible_nominal(
        &self,
        source: SourceUnitId,
        declaration: DeclarationId,
        kind: NominalKind,
    ) -> bool {
        if !matches!(kind, NominalKind::Class | NominalKind::ValueClass) {
            return false;
        }
        let name_span = self.names.index().declarations()[declaration.index()].name_span();
        let trusted_builder = self
            .environment
            .is_authorized_text_source(name_span.source_id())
            && self.sources.slice(name_span) == Ok("StringBuilder");
        if trusted_builder {
            return self
                .environment
                .is_authorized_text_source(self.file(source).source_id());
        }
        let trusted_time_value = self
            .environment
            .is_authorized_time_source(name_span.source_id())
            && matches!(
                self.sources.slice(name_span),
                Ok("Duration" | "TimeMark" | "Instant")
            );
        if trusted_time_value {
            return self
                .environment
                .is_authorized_time_source(self.file(source).source_id());
        }
        // SPEC-1590：任意精度数值的系数须保持规范化（零无符号、最高段非零），用户直接构造
        // 会绕过这一不变量；只有授权的 big 标准源可构造。
        let trusted_big_number = self
            .environment
            .is_authorized_big_number_source(name_span.source_id())
            && matches!(self.sources.slice(name_span), Ok("BigInt" | "BigDecimal"));
        if trusted_big_number {
            return self
                .environment
                .is_authorized_big_number_source(self.file(source).source_id());
        }
        true
    }
}
