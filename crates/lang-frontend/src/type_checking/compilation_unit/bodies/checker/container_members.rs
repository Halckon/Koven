//! SPEC-0197 compilation-unit 顺序容器成员与可变位置判定。

use crate::{
    ast::ExpressionId,
    diagnostic::codes,
    name_resolution::SourceUnitId,
    parser::Expression,
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypeError, IntrinsicTypeConstructor, SequentialContainerKind,
        TypeCheckingError, UnitContainerSizeDescriptor, UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

use super::super::BodyChecker;

impl BodyChecker<'_> {
    pub(in super::super) fn container_member_type(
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
        if matches!(name, "getOrNull" | "firstOrNull" | "lastOrNull") {
            self.emit(
                codes::INVALID_CONTAINER_MEMBER,
                &format!("{name} must be called as a method"),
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
        if name == "swap" {
            let message = if container.elements_are_mutable() {
                "swap must be called as a method"
            } else {
                "sequential container does not support 'swap'"
            };
            self.emit(codes::INVALID_CONTAINER_MEMBER, message, name_span)?;
            return Ok(Some(self.error_type()));
        }
        Ok(None)
    }

    pub(in super::super) fn is_inout_argument_syntax(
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

    pub(in super::super) fn is_mutable_inout_place(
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

    pub(in super::super) fn is_read_only_container_size(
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
                    constructor: IntrinsicTypeConstructor::View
                        | IntrinsicTypeConstructor::Map
                        | IntrinsicTypeConstructor::MutableMap,
                    ..
                })
            ))
            && self
                .sources
                .slice(*name_span)
                .map_err(TypeCheckingError::from)?
                == "size")
    }
}
