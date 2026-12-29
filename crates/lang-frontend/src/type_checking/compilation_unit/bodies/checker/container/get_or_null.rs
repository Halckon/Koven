//! Type checking for the compiler-bound getOrNull, firstOrNull and lastOrNull members.

use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::{Severity, codes},
    name_resolution::SourceUnitId,
    parser::{CallArgument, Expression},
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypeError, Copyability, ExpressionCategory,
        IntrinsicTypeConstructor, ParameterMode, TypeCheckingError,
        UnitContainerGetOrNullDescriptor, UnitContainerLookupPosition, UnitExpressionId,
        UnitFunctionParameterType, UnitTypeId, UnitTypeKind,
        argument_mapping::{MappedParameter, map_arguments},
    },
};

use super::{BodyChecker, CallOperandFlow, ExpressionCheck};

impl BodyChecker<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_container_get_or_null_call(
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
            safe: false,
            ..
        } = *self
            .file(source)
            .ast()
            .expressions()
            .get(callee)
            .map_err(TypeCheckingError::from)?
            .payload()
        else {
            return Ok(None);
        };
        let name = self
            .sources
            .slice(name_span)
            .map_err(TypeCheckingError::from)?;
        // 首尾查询没有下标实参；`None` 表示位置由 `getOrNull` 的实参给出。
        let end = match name {
            "getOrNull" => None,
            "firstOrNull" => Some(UnitContainerLookupPosition::First),
            "lastOrNull" => Some(UnitContainerLookupPosition::Last),
            _ => return Ok(None),
        };
        if self.is_resolved_package_receiver(source, receiver)? {
            return Ok(None);
        }

        let diagnostics = self.diagnostics.len();
        let deferred = self.deferred_facts.len();
        let checked_receiver = self.check_expression(source, receiver, None, None, return_type)?;
        let element_type = match self.container_parts(checked_receiver.ty) {
            Some((_, element)) => element,
            None => match self.signatures.types().get(checked_receiver.ty) {
                Some(UnitTypeKind::Intrinsic {
                    constructor: IntrinsicTypeConstructor::View,
                    arguments,
                }) if end.is_some() && arguments.len() == 1 => arguments[0],
                _ => return Ok(None),
            },
        };
        if !type_arguments.is_empty() {
            self.emit(
                codes::TYPE_ARGUMENT_ARITY,
                &format!("{name} accepts no type arguments"),
                name_span,
            )?;
            return CallOperandFlow::check_rejected_after_receiver(
                self,
                source,
                expression,
                receiver,
                checked_receiver,
                arguments,
                return_type,
            )
            .map(Some);
        }

        let int = self.builtin(BuiltinType::Int);
        let index_parameter = [MappedParameter {
            name: Some("index".into()),
            mode: ParameterMode::Value,
            ty: int,
            span: None,
        }];
        let parameters = if end.is_some() {
            &index_parameter[..0]
        } else {
            &index_parameter[..]
        };
        if let Err(error) = map_arguments(self.sources, parameters, arguments, call_span, |_| {
            Ok(false)
        })? {
            self.emit_mapping_error(error)?;
            return CallOperandFlow::check_rejected_after_receiver(
                self,
                source,
                expression,
                receiver,
                checked_receiver,
                arguments,
                return_type,
            )
            .map(Some);
        }

        let index = arguments.first().map(|argument| argument.value);
        let expression = UnitExpressionId::new(source, expression);
        let mut flow = CallOperandFlow::after_receiver(self, source, receiver, checked_receiver)?;
        let checked_index = index
            .map(|index| flow.check(self, source, index, Some(int), None, return_type))
            .transpose()?;
        flow.record_completion(self, expression);
        let falls_through = flow.falls_through();
        let failed = Some(ExpressionCheck {
            ty: self.error_type(),
            falls_through,
        });
        if checked_index.is_some_and(|checked| self.is_error(checked.ty))
            || self.diagnostics[diagnostics..]
                .iter()
                .any(|diagnostic| diagnostic.severity() == Severity::Error)
        {
            return Ok(failed);
        }
        let index_pending = checked_index.is_some_and(|checked| {
            self.is_deferred(checked.ty) || self.contains_unresolved_call_type(checked.ty)
        });
        if let (Some(index), Some(checked)) = (index, checked_index)
            && !index_pending
            && !self.assignable(checked.ty, int)
        {
            let index_span = self
                .file(source)
                .ast()
                .expressions()
                .get(index)
                .map_err(TypeCheckingError::from)?
                .span();
            self.emit(
                codes::TYPE_MISMATCH,
                "expression type does not match the expected type",
                index_span,
            )?;
            return Ok(failed);
        }

        let result_type = match self.signatures.types().get(element_type) {
            Some(UnitTypeKind::Nullable(_)) => element_type,
            _ => self
                .signatures
                .types_mut()
                .intern(UnitTypeKind::Nullable(element_type)),
        };
        let (copyability, pending_fields) = self.copyability_and_pending_fields(element_type);
        let result = Some(ExpressionCheck {
            ty: result_type,
            falls_through,
        });
        if index_pending
            || self.contains_unresolved_call_type(checked_receiver.ty)
            || self.has_pending_storage_operands(
                source,
                receiver,
                index.unwrap_or(receiver),
                deferred,
            )
            || pending_fields
            || copyability == Copyability::Unknown
        {
            self.note_pending_storage_value(expression, result_type);
            return Ok(result);
        }
        match copyability {
            Copyability::Copyable => {}
            Copyability::MoveOnly => {
                self.emit(
                    codes::MOVE_FROM_CONTAINER_ELEMENT,
                    &format!("{name} requires a Copyable sequential container element"),
                    call_span,
                )?;
                return Ok(failed);
            }
            Copyability::Error | Copyability::Unknown => return Ok(failed),
        }

        let position = match (end, index) {
            (Some(end), None) => end,
            (None, Some(index)) => {
                UnitContainerLookupPosition::Index(UnitExpressionId::new(source, index))
            }
            _ => unreachable!("argument mapping fixed the lookup arity"),
        };
        let function = self.signatures.types_mut().intern(UnitTypeKind::Function {
            move_only: false,
            parameters: parameters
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
            .container_get_or_nulls
            .push(UnitContainerGetOrNullDescriptor {
                expression,
                receiver: UnitExpressionId::new(source, receiver),
                position,
                container_type: checked_receiver.ty,
                element_type,
                result_type,
            });
        Ok(result)
    }
}
