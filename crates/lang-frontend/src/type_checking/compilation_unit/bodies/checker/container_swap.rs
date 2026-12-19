//! `Array<T>.swap(i, j)` 与 `MutableList<T>.swap(i, j)` 类型检查。

use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    name_resolution::SourceUnitId,
    parser::{CallArgument, Expression},
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypeError, ExpressionCategory, ParameterMode,
        SequentialContainerKind, TypeCheckingError, UnitContainerSwapDescriptor, UnitExpressionId,
        UnitFunctionParameterType, UnitTypeId, UnitTypeKind,
        argument_mapping::{MappedParameter, map_arguments},
    },
};

use super::super::{BodyChecker, ExpressionCheck, call_operand_flow::CallOperandFlow};

impl BodyChecker<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(in super::super) fn check_container_swap_call(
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
                != "swap"
            || self.is_resolved_package_receiver(source, receiver)?
        {
            return Ok(None);
        }
        let receiver_result = self.check_expression(source, receiver, None, None, return_type)?;
        let Some((container, element_type)) = self.container_parts(receiver_result.ty) else {
            return Ok(None);
        };
        let rejection = if !container.elements_are_mutable() {
            Some((
                codes::INVALID_CONTAINER_MEMBER,
                "sequential container does not support 'swap'".to_owned(),
            ))
        } else if !type_arguments.is_empty() {
            let name = match container {
                SequentialContainerKind::Array => "Array",
                SequentialContainerKind::MutableList => "MutableList",
                SequentialContainerKind::List => "List",
            };
            Some((
                codes::TYPE_ARGUMENT_ARITY,
                format!("{name}.swap accepts no type arguments"),
            ))
        } else {
            None
        };
        if let Some((code, message)) = rejection {
            self.emit(code, &message, name_span)?;
            return CallOperandFlow::check_rejected_after_receiver(
                self,
                source,
                expression,
                receiver,
                receiver_result,
                arguments,
                return_type,
            )
            .map(Some);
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
                ty: int_type,
                span: None,
            },
        ];
        if let Err(error) = map_arguments(self.sources, &parameters, arguments, call_span, |_| {
            Ok(false)
        })? {
            self.emit_mapping_error(error)?;
            return CallOperandFlow::check_rejected_after_receiver(
                self,
                source,
                expression,
                receiver,
                receiver_result,
                arguments,
                return_type,
            )
            .map(Some);
        }
        let mut flow = CallOperandFlow::after_receiver(self, source, receiver, receiver_result)?;
        for index_arg in [&arguments[0], &arguments[1]] {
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
        }
        flow.record_completion(self, UnitExpressionId::new(source, expression));
        let unit_type = self.builtin(BuiltinType::Unit);
        let function = self.signatures.types_mut().intern(UnitTypeKind::Function {
            move_only: false,
            parameters: vec![
                UnitFunctionParameterType::new(ParameterMode::Value, int_type),
                UnitFunctionParameterType::new(ParameterMode::Value, int_type),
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
            &[receiver, arguments[0].value, arguments[1].value],
            deferred,
            unit_type,
        ) {
            self.parts
                .container_swaps
                .push(UnitContainerSwapDescriptor::new(
                    UnitExpressionId::new(source, expression),
                    UnitExpressionId::new(source, receiver),
                    UnitExpressionId::new(source, arguments[0].value),
                    UnitExpressionId::new(source, arguments[1].value),
                    container,
                    receiver_result.ty,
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
