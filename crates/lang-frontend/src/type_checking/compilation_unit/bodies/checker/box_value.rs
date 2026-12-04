//! Phase 2 publication of the intrinsic Box payload access and consuming call.

use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    name_resolution::SourceUnitId,
    parser::{CallArgument, Expression},
    source::Span,
    type_checking::{
        CompilationUnitTypeError, ExpressionCategory, IntrinsicTypeConstructor, TypeCheckingError,
        UnitExpressionId, UnitTypeId, UnitTypeKind,
        argument_mapping::{MappedParameter, map_arguments},
    },
};

use super::{BodyChecker, ExpressionCheck};

impl BodyChecker<'_> {
    pub(super) fn check_box_unbox_call(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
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
        if self
            .sources
            .slice(name_span)
            .map_err(TypeCheckingError::from)?
            != "unbox"
            || self.is_resolved_package_receiver(source, receiver)?
        {
            return Ok(None);
        }
        let call = UnitExpressionId::new(source, expression);
        self.parts.box_unbox_receivers.remove(&call);
        let deferred = self.deferred_facts.len();
        let checked = self.check_expression(source, receiver, None, None, return_type)?;
        let Some(payload) = self.intrinsic_box_payload(checked.ty) else {
            return Ok(None);
        };
        if self.construction_type_contains_poison(payload) {
            return Ok(None);
        }
        if !type_arguments.is_empty() {
            self.emit(
                codes::TYPE_ARGUMENT_ARITY,
                "Box.unbox accepts no type arguments",
                name_span,
            )?;
            self.check_call_arguments_without_expected(source, arguments, return_type)?;
            return Ok(Some(ExpressionCheck {
                ty: self.error_type(),
                falls_through: checked.falls_through,
            }));
        }
        let span = self
            .file(source)
            .ast()
            .expressions()
            .get(expression)
            .map_err(TypeCheckingError::from)?
            .span();
        let parameters: [MappedParameter<UnitTypeId>; 0] = [];
        if let Err(error) =
            map_arguments(self.sources, &parameters, arguments, span, |_| Ok(false))?
        {
            self.emit_mapping_error(error)?;
            self.check_call_arguments_without_expected(source, arguments, return_type)?;
            return Ok(Some(ExpressionCheck {
                ty: self.error_type(),
                falls_through: checked.falls_through,
            }));
        }
        let function = self.signatures.types_mut().intern(UnitTypeKind::Function {
            move_only: false,
            parameters: Vec::new(),
            return_type: payload,
        });
        self.record_expression(source, callee, function);
        self.parts.expression_categories.insert(
            UnitExpressionId::new(source, callee),
            ExpressionCategory::Temporary,
        );
        let receiver = UnitExpressionId::new(source, receiver);
        if self.storage_value_is_pending(receiver)
            || self.replacement_value_pending(receiver, checked.ty, deferred)
        {
            self.note_pending_storage_value(call, payload);
        } else {
            self.parts.box_unbox_receivers.insert(call, receiver);
        }
        Ok(Some(ExpressionCheck {
            ty: payload,
            falls_through: checked.falls_through,
        }))
    }

    pub(super) fn box_value_type(
        &mut self,
        expression: UnitExpressionId,
        receiver: UnitExpressionId,
        receiver_type: UnitTypeId,
        name_span: Span,
        safe: bool,
        receiver_pending: bool,
    ) -> Result<Option<UnitTypeId>, CompilationUnitTypeError> {
        self.parts.box_value_receivers.remove(&expression);
        let Some(payload) = self.intrinsic_box_payload(receiver_type) else {
            return Ok(None);
        };
        if safe
            || self.construction_type_contains_poison(payload)
            || self
                .sources
                .slice(name_span)
                .map_err(TypeCheckingError::from)?
                != "value"
        {
            return Ok(None);
        }
        if receiver_pending {
            self.note_pending_storage_value(expression, payload);
        } else {
            self.parts.box_value_receivers.insert(expression, receiver);
        }
        Ok(Some(payload))
    }

    fn intrinsic_box_payload(&self, ty: UnitTypeId) -> Option<UnitTypeId> {
        match self.signatures.types().get(ty)? {
            UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::Box,
                arguments,
            } => {
                let [payload] = arguments.as_slice() else {
                    return None;
                };
                Some(*payload)
            }
            _ => None,
        }
    }
}
