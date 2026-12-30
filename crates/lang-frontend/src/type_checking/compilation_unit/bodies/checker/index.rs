//! Type contracts and publication for container subscripts.

use crate::{
    ast::ExpressionId,
    diagnostic::codes,
    name_resolution::SourceUnitId,
    parser::{BinaryOperator, Expression},
    type_checking::{
        BuiltinType, CompilationUnitTypeError, Copyability, DeferredReason,
        SequentialContainerKind, TypeCheckingError, UnitElementPlaceDescriptor, UnitExpressionId,
        UnitTypeId,
    },
};

use super::{BodyChecker, ExpressionCheck, while_flow::PendingControlSite};

impl BodyChecker<'_> {
    pub(super) fn check_index(
        &mut self,
        expression: UnitExpressionId,
        receiver: ExpressionId,
        index: ExpressionId,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let source = expression.source_unit();
        let deferred = self.deferred_facts.len();
        let checked = self.check_expression(source, receiver, None, None, return_type)?;
        if let Some(result) =
            self.check_map_index(expression, receiver, checked, index, return_type, deferred)?
        {
            return Ok(result);
        }
        self.check_sequential_index(expression, receiver, index, return_type, checked, deferred)
    }

    pub(super) fn note_read_only_operands(
        &mut self,
        source: SourceUnitId,
        operator: BinaryOperator,
        operands: [ExpressionId; 2],
    ) -> Result<(), CompilationUnitTypeError> {
        if operator.reads_operands_in_place() {
            for operand in operands {
                self.note_read_only_operand(source, operand)?;
            }
        }
        Ok(())
    }

    /// 登记比较、`+` 或插值的下标操作数；分组括号透明，须在检查该操作数之前调用。
    pub(super) fn note_read_only_operand(
        &mut self,
        source: SourceUnitId,
        mut operand: ExpressionId,
    ) -> Result<(), CompilationUnitTypeError> {
        loop {
            let node = self
                .file(source)
                .ast()
                .expressions()
                .get(operand)
                .map_err(TypeCheckingError::from)?;
            match node.payload() {
                Expression::Group { expression } => operand = *expression,
                Expression::Index { .. } => {
                    self.read_only_subscripts
                        .insert(UnitExpressionId::new(source, operand));
                    return Ok(());
                }
                _ => return Ok(()),
            }
        }
    }

    pub(super) fn check_subscript_operand(
        &mut self,
        expression: UnitExpressionId,
        receiver: ExpressionId,
        receiver_result: ExpressionCheck,
        index: ExpressionId,
        expected: Option<UnitTypeId>,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let source = expression.source_unit();
        let receiver_completes =
            self.has_pending_expression_exit(source, receiver, receiver_result)?;
        let result = self.check_loop_paths(
            receiver_result.falls_through,
            receiver_completes,
            |checker| checker.check_expression(source, index, expected, None, return_type),
        )?;
        let completes =
            receiver_completes && self.has_pending_expression_exit(source, index, result)?;
        self.note_pending_exit(PendingControlSite::Expression(expression), completes);
        Ok(result)
    }

    fn check_sequential_index(
        &mut self,
        expression: UnitExpressionId,
        receiver: ExpressionId,
        index: ExpressionId,
        return_type: UnitTypeId,
        receiver_result: ExpressionCheck,
        deferred: usize,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let source = expression.source_unit();
        let target = if let Some((container, element)) = self.container_parts(receiver_result.ty) {
            Some((Some(container), element))
        } else if let Some(crate::type_checking::UnitTypeKind::Intrinsic {
            constructor: crate::type_checking::IntrinsicTypeConstructor::View,
            arguments,
        }) = self.signatures.types().get(receiver_result.ty)
            && arguments.len() == 1
            && (self
                .environment
                .is_authorized_range_source(self.file(source).source_id())
                // Copyable 元素与 `List` 一样在任何值语境取得副本；MoveOnly 元素只限只读运算的操作数。
                || match self.copyability_of(arguments[0]) {
                    Copyability::Copyable => true,
                    Copyability::MoveOnly => self.read_only_subscripts.contains(&expression),
                    _ => false,
                })
        {
            Some((None, arguments[0]))
        } else {
            None
        };
        let Some((container, element)) = target else {
            let index_result = self.check_subscript_operand(
                expression,
                receiver,
                receiver_result,
                index,
                None,
                return_type,
            )?;
            return Ok(ExpressionCheck {
                ty: self.deferred_type(DeferredReason::Index),
                falls_through: receiver_result.falls_through && index_result.falls_through,
            });
        };
        let int = self.builtin(BuiltinType::Int);
        let index_result = self.check_subscript_operand(
            expression,
            receiver,
            receiver_result,
            index,
            None,
            return_type,
        )?;
        let falls_through = receiver_result.falls_through && index_result.falls_through;
        if !self.assignable(index_result.ty, int)
            && !self.is_error(index_result.ty)
            && !self.is_deferred(index_result.ty)
        {
            self.emit(
                codes::INVALID_CONTAINER_INDEX,
                "sequential container index must have type Int",
                self.file(source)
                    .ast()
                    .expressions()
                    .get(index)
                    .map_err(TypeCheckingError::from)?
                    .span(),
            )?;
            return Ok(ExpressionCheck {
                ty: self.error_type(),
                falls_through,
            });
        }
        if self.is_error(index_result.ty) {
            return Ok(ExpressionCheck {
                ty: self.error_type(),
                falls_through,
            });
        }
        if self.is_deferred(index_result.ty) {
            return Ok(ExpressionCheck {
                ty: self.deferred_type(DeferredReason::Index),
                falls_through,
            });
        }
        if self.construction_type_contains_poison(element) {
            return Ok(ExpressionCheck {
                ty: self.deferred_type(DeferredReason::Index),
                falls_through,
            });
        }
        if self.has_pending_storage_operands(source, receiver, index, deferred) {
            self.note_pending_storage_value(expression, element);
            return Ok(ExpressionCheck {
                ty: element,
                falls_through,
            });
        }
        if let Some(container) = container {
            self.parts
                .element_places
                .push(UnitElementPlaceDescriptor::new(
                    expression,
                    UnitExpressionId::new(source, receiver),
                    UnitExpressionId::new(source, index),
                    container,
                    element,
                ));
        } else {
            self.parts.range_element_places.push(
                crate::type_checking::UnitRangeElementPlaceDescriptor::new(
                    expression,
                    UnitExpressionId::new(source, receiver),
                    UnitExpressionId::new(source, index),
                    element,
                ),
            );
        }
        Ok(ExpressionCheck {
            ty: element,
            falls_through,
        })
    }

    pub(super) fn sequential_element_contract(
        &self,
        source: SourceUnitId,
        expression: ExpressionId,
    ) -> Option<(SequentialContainerKind, UnitTypeId)> {
        let key = UnitExpressionId::new(source, expression);
        if let Some(place) = self
            .parts
            .element_places
            .iter()
            .copied()
            .find(|place| place.expression() == key)
        {
            return Some((place.container(), place.element_type()));
        }
        match self
            .file(source)
            .ast()
            .expressions()
            .get(expression)
            .ok()?
            .payload()
        {
            Expression::Group { expression } => {
                self.sequential_element_contract(source, *expression)
            }
            Expression::Index { receiver, .. } if self.storage_value_is_pending(key) => {
                // Type checking still needs the element and mutability for a
                // pending write or inout argument. No executable place exists.
                self.checked_sequential_receiver(source, *receiver)
            }
            _ => None,
        }
    }

    pub(super) fn is_known_read_only_index(
        &self,
        source: SourceUnitId,
        expression: ExpressionId,
    ) -> bool {
        let Ok(node) = self.file(source).ast().expressions().get(expression) else {
            return false;
        };
        match node.payload() {
            Expression::Group { expression } => self.is_known_read_only_index(source, *expression),
            Expression::Index { receiver, .. } => self
                .checked_sequential_receiver(source, *receiver)
                .is_some_and(|(container, _)| !container.elements_are_mutable()),
            _ => false,
        }
    }

    fn checked_sequential_receiver(
        &self,
        source: SourceUnitId,
        receiver: ExpressionId,
    ) -> Option<(SequentialContainerKind, UnitTypeId)> {
        let ty = *self
            .parts
            .expression_types
            .get(&UnitExpressionId::new(source, receiver))?;
        self.container_parts(ty)
    }
}
